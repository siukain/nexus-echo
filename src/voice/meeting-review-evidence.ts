import {createRequire as reviewEvidenceRequire} from 'node:module';
const __reviewEvidenceNative=process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_MEETING_REVIEW_EVIDENCE==='original'?null:(()=>{
  try{return reviewEvidenceRequire(import.meta.url)('../../rust/meeting-review-evidence-rs/index.cjs');}
  catch(cause){throw new Error('No se pudo cargar la evidencia Rust de revisión. Ejecuta npm run native:build.',{cause});}
})();
if(__reviewEvidenceNative){
  // @ts-ignore The native façade rebinds the original function declarations.
  identityEvidenceFailure=(agendaIds:string[],segmentIds:string[],objectiveIds:string[])=>__reviewEvidenceNative.identityEvidenceFailure(agendaIds,segmentIds,objectiveIds);
  // @ts-ignore The native façade rebinds the original function declarations.
  requiredEvidenceMissing=(counts:number[],required:boolean[])=>__reviewEvidenceNative.requiredEvidenceMissing(counts,required);
  // @ts-ignore The native façade rebinds the original function declarations.
  citationMatches=(text:string,speaker:string,time:number|undefined,quote:string,expectedSpeaker:string,expectedTime:number|undefined)=>__reviewEvidenceNative.citationMatches(text,speaker,time,quote,expectedSpeaker,expectedTime);
  // @ts-ignore The native façade rebinds the original function declarations.
  resultEvidenceMissing=(statuses:string[],counts:number[])=>__reviewEvidenceNative.resultEvidenceMissing(statuses,counts);
}/** Native factual predicates; Node keeps ordered orchestration, Zod, JSON and Error objects. */
export function identityEvidenceFailure(agendaIds: string[], segmentIds: string[], objectiveIds: string[]): string|null {
  if (new Set(agendaIds).size !== agendaIds.length || new Set(segmentIds).size !== segmentIds.length) return 'IDs duplicados';
  if (objectiveIds.length !== agendaIds.length || new Set(objectiveIds).size !== agendaIds.length || objectiveIds.some(id=>!agendaIds.includes(id))) return 'Objetivos del informe no coinciden con la pauta';
  return null;
}
export function requiredEvidenceMissing(counts: number[], required: boolean[]): boolean {
  return counts.some((count,index)=>required[index]&&!count);
}
export function citationMatches(text: string, speaker: string, timestamp: number|undefined, quote: string, expectedSpeaker: string, expectedTimestamp: number|undefined): boolean {
  return text.includes(quote) && expectedSpeaker === speaker && (expectedTimestamp === undefined || expectedTimestamp === timestamp);
}
export function resultEvidenceMissing(statuses: string[], counts: number[]): boolean {
  return statuses.some((status,index)=>['cumplido','parcial'].includes(status)&&!counts[index]);
}
