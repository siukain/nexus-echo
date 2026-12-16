import {createRequire as policyNativeRequire} from 'node:module';
const __nativePolicy=process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_COPILOT_ADVICE_POLICY==='original'?null:(()=>{
 try{return policyNativeRequire(import.meta.url)('../../rust/copilot-advice-policy-rs/index.cjs');}
 catch(cause){throw new Error('No se pudo cargar el núcleo Rust. Ejecuta npm run native:build.',{cause});}
})();
if(__nativePolicy){
 // @ts-ignore Permanent binding forwards only declared parameters.
 contextEntryIndexes=(timestamps:number[],cutoff:number,unsummarizedAfter:number)=>__nativePolicy.contextEntryIndexes(timestamps,cutoff,unsummarizedAfter);
 // @ts-ignore Permanent binding forwards only declared parameters.
 adviceContextPrefix=(context:string,coverage:string,previousJSON:string,previousTail:string[],memoryJSON:string,supportJSON:string)=>__nativePolicy.adviceContextPrefix(context,coverage,previousJSON,previousTail,memoryJSON,supportJSON);
 // @ts-ignore Permanent binding forwards only declared parameters.
 advicePrompt=(prefix:string,contextText:string,question:string,manual:boolean)=>__nativePolicy.advicePrompt(prefix,contextText,question,manual);
}/** Pure advice context/prompt assembly; clocks and serialized facts are supplied by Node. */
export function contextEntryIndexes(timestamps: number[], cutoff: number, unsummarizedAfter: number): number[] {
  return timestamps.flatMap((timestamp,index)=>timestamp>=cutoff||timestamp>unsummarizedAfter?[index]:[]);
}
export function adviceContextPrefix(context: string, coverage: string, previousJSON: string, previousTail: string[], memoryJSON: string, supportJSON: string): string {
  const prefix=context.trim()?`[CONTEXTO DE LA LLAMADA: pauta seleccionada o contexto manual]\n${context.trim()}\n\n`:'';
  return prefix+
    `[COBERTURA DE CAPTURA: no asumir conversación completa]\n${coverage}\n\n`+
    `[ANTECEDENTES DE LLAMADAS ANTERIORES CON ESTE CLIENTE, confirmar vigencia; no son acuerdos nuevos]\n${previousJSON}\n\n`+
    `[CIERRE LITERAL DE LA LLAMADA ANTERIOR, puede contener acuerdos aún sin resumir]\n${previousTail.join('\n')}\n\n`+
    `[MEMORIA FACTUAL DE ESTA LLAMADA]\n${memoryJSON}\n\n`+
    `[ÚLTIMO APOYO MOSTRADO, no repetir ni confundir con acuerdos]\n${supportJSON}\n\n`;
}
export function advicePrompt(prefix: string, contextText: string, question: string, manual: boolean): string {
  return prefix+(question
    ?`[PREGUNTA DIRECTA DE USUARIO] Consulta escrita: ${question}\nResponde en focus; usa los otros campos solo si ayudan.\n\nTranscripción reciente:\n${contextText}`
    :manual
    ?`[PREGUNTA DIRECTA DE USUARIO] Dame el mejor consejo para decir ahora mismo.\n\nTranscripción reciente:\n${contextText}`
    :`Transcripción reciente de la llamada (más nueva al final):\n${contextText}\n\nSi corresponde, dame tu consejo. Si no hay nada útil que agregar todavía, responde solo con "—".`);
}
