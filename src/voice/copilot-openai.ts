import { openAIParameters, openAIErrorMessage } from './copilot-openai-protocol.js';
import OpenAI from 'openai';

export interface OpenAIResult { text: string; model: string; inputTokens: number; outputTokens: number; firstTokenMs?: number }
export class OpenAIBrain {
  constructor(private readonly client: OpenAI | null, readonly model: string,
    readonly deepModel = model) {}
  get configured(): boolean { return !!this.client && !!this.model; }
  async run(prompt: string, instructions: string, signal?: AbortSignal, deep = false,
    onDelta?: (text: string, accumulated: string) => void): Promise<OpenAIResult> {
    if (!this.configured) throw new Error('OpenAI API requiere OPENAI_API_KEY en el servidor.');
    if (signal?.aborted) throw new Error('Análisis cancelado');
    try {
      const requestedEffort = process.env[deep ? 'COPILOT_OPENAI_DEEP_EFFORT' : 'COPILOT_OPENAI_EFFORT'] ?? (deep ? 'low' : 'none');
      // Preserve the SDK 4.104-compatible type surface while native policy retains runtime 'none'.
      const parameters = openAIParameters(this.model, this.deepModel, prompt, instructions, requestedEffort, deep);
      const options = { signal, timeout: deep ? 120000 : 30000, maxRetries: 0 };
      let response: OpenAI.Responses.Response | undefined;
      let firstTokenMs: number | undefined;
      let streamedText='';
      if (onDelta && !deep) {
        const started=performance.now();let accumulated='';
        const stream=await this.client!.responses.create({...parameters,stream:true},options);
        for await (const event of stream) {
          if(event.type==='response.output_text.delta') {
            firstTokenMs ??= Math.round(performance.now()-started);
            accumulated+=event.delta;streamedText=accumulated;onDelta(event.delta,accumulated);
          } else if(event.type==='response.completed') response=event.response;
          else if(event.type==='response.failed'||event.type==='response.incomplete'||event.type==='error') throw new Error('Respuesta incompleta');
        }
      } else response=await this.client!.responses.create(parameters,options);
      if(!response)throw new Error('Respuesta incompleta');
      if (response.status !== 'completed')
        throw new Error('Respuesta incompleta');
      // Streaming completion events do not always carry the SDK's output_text convenience field.
      const text=response.output_text || response.output?.flatMap(item=>item.type==='message'
        ? item.content.flatMap(part=>part.type==='output_text'?[part.text]:[]) : []).join('') || streamedText;
      if(!text.trim())throw new Error('Respuesta incompleta');
      return { text: text.trim(), model: response.model,
        inputTokens: response.usage?.input_tokens ?? 0, outputTokens: response.usage?.output_tokens ?? 0,
        ...(firstTokenMs===undefined?{}:{firstTokenMs}) };
    } catch (error) {
      if (signal?.aborted) throw new Error('Análisis cancelado');
      // Provider diagnostics can contain request content or credentials; never expose them.
      const status = error instanceof OpenAI.APIError ? error.status : undefined;
      throw new Error(openAIErrorMessage(status));
    }
  }
}
