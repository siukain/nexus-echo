import {createRequire as policyRequire} from 'node:module';
const nativePolicy=process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_COPILOT_OPENAI_PROTOCOL==='original'
 ? null : (()=>{try{return policyRequire(import.meta.url)('../../rust/copilot-openai-protocol-rs/index.cjs');}catch(cause){throw new Error('No se pudo cargar la política OpenAI Rust. Ejecuta npm run native:build.',{cause});}})();
if(nativePolicy){
 // @ts-ignore The native façade rebinds the original declarations behind their public signatures.
 openAIParameters=(model:string,deepModel:string,prompt:string,instructions:string,requestedEffort:string,deep:boolean)=>nativePolicy.openAIParameters(model,deepModel,prompt,instructions,requestedEffort,deep);
 // @ts-ignore The native façade rebinds the original declarations behind their public signatures.
 openAIErrorMessage=(status:number|undefined)=>nativePolicy.openAIErrorMessage(status);
}/** Pure Responses request policy; transport, SDK identity and cancellation stay in Node. */
export interface OpenAIParameters {
  model: string; instructions: string; reasoning?: {effort: 'low'|'medium'|'high'};
  input: string; store: false; max_output_tokens: number;
}
export function openAIParameters(model: string, deepModel: string, prompt: string, instructions: string, requestedEffort: string, deep: boolean): OpenAIParameters {
  const effort = ['none','low','medium','high'].includes(requestedEffort) ? requestedEffort : deep ? 'low' : 'none';
  return {model: deep ? deepModel : model, instructions,
    ...(/^gpt-[56]/.test(deep ? deepModel : model) ? {reasoning: {effort: effort as 'low'|'medium'|'high'}} : {}),
    input: prompt, store: false as const, max_output_tokens: deep ? 6000 : 650};
}
export function openAIErrorMessage(status: number | undefined): string {
  return status === 401 ? 'OpenAI API: clave inválida.' : status === 429
    ? 'OpenAI API: límite o saldo insuficiente.'
    : 'OpenAI API no completó la respuesta. No se cambió de proveedor.';
}
