import {createRequire as policyNativeRequire} from 'node:module';
const __nativePolicy=process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_COPILOT_TRANSPORT_POLICY==='original'?null:(()=>{
 try{return policyNativeRequire(import.meta.url)('../../rust/copilot-transport-policy-rs/index.cjs');}
 catch(cause){throw new Error('No se pudo cargar el núcleo Rust. Ejecuta npm run native:build.',{cause});}
})();
if(__nativePolicy){
 // @ts-ignore Permanent binding forwards only declared parameters.
 loopbackAddress=(address:string)=>__nativePolicy.loopbackAddress(address);
 // @ts-ignore Permanent binding forwards only declared parameters.
 originFactsAllowed=(hostMatches:boolean,isGet:boolean,originPresent:boolean,originMatches:boolean)=>__nativePolicy.originFactsAllowed(hostMatches,isGet,originPresent,originMatches);
 // @ts-ignore Permanent binding forwards only declared parameters.
 finalTranscriptValid=(path:string,itemId:unknown,text:unknown,captureStart:unknown,captureEnd:unknown,transcriptAvailable:unknown)=>__nativePolicy.finalTranscriptValid(path,itemId,text,captureStart,captureEnd,transcriptAvailable);
 // @ts-ignore Permanent binding forwards only declared parameters.
 makeTranscriptionSession=()=>__nativePolicy.makeTranscriptionSession();
}/** Pure transport decisions; Node retains HTTP handles, URL parsing and I/O. */
export function loopbackAddress(address: string): boolean {
  return ['127.0.0.1', '::1', '::ffff:127.0.0.1'].includes(address);
}
export function originFactsAllowed(hostMatches: boolean, isGet: boolean, originPresent: boolean, originMatches: boolean): boolean {
  return hostMatches && (isGet ? !originPresent || originMatches : originMatches);
}
export function finalTranscriptValid(path: string, itemId: unknown, text: unknown, captureStart: unknown, captureEnd: unknown, transcriptAvailable: unknown): boolean {
  return path.endsWith('/final') && typeof itemId === 'string' && itemId.length <= 150 &&
    typeof text === 'string' && text.length <= 16000 &&
    [captureStart, captureEnd, transcriptAvailable].every(Number.isFinite) && (captureEnd as number) >= (captureStart as number);
}
export function makeTranscriptionSession() {
  return {type:'transcription',audio:{input:{format:{type:'audio/pcm',rate:24000},transcription:{model:'gpt-live-transcribe',delay:'minimal'},turn_detection:null}}};
}
