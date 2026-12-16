import {createRequire as reviewPolicyRequire} from 'node:module';
const __reviewPolicyNative=process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_MEETING_REVIEW_POLICY==='original'?null:(()=>{
  try{return reviewPolicyRequire(import.meta.url)('../../rust/meeting-review-policy-rs/index.cjs');}
  catch(cause){throw new Error('No se pudo cargar la política Rust de revisión. Ejecuta npm run native:build.',{cause});}
})();
if(__reviewPolicyNative){
  // @ts-ignore The native façade rebinds the original function declarations.
  reviewIsStale=(agenda:number,transcript:number,priorAgenda:number,priorTranscript:number)=>__reviewPolicyNative.reviewIsStale(agenda,transcript,priorAgenda,priorTranscript);
  // @ts-ignore The native façade rebinds the original function declarations.
  cachedReviewIndex=(fingerprints:string[],statuses:string[],fingerprint:string)=>__reviewPolicyNative.cachedReviewIndex(fingerprints,statuses,fingerprint);
  // @ts-ignore The native façade rebinds the original function declarations.
  spokenReviewIndex=(statuses:string[],stale:boolean[])=>__reviewPolicyNative.spokenReviewIndex(statuses,stale);
}/** Pure review cache/selection policy; the caller retains review objects and IO. */
export function reviewIsStale(agenda: number, transcript: number, priorAgenda: number, priorTranscript: number): boolean {
  return priorAgenda !== agenda || priorTranscript !== transcript;
}
export function cachedReviewIndex(fingerprints: string[], statuses: string[], fingerprint: string): number {
  return fingerprints.findIndex((value, index) => value === fingerprint && ['queued','running','completed'].includes(statuses[index]));
}
export function spokenReviewIndex(statuses: string[], stale: boolean[]): number {
  for (let index = statuses.length - 1; index >= 0; index--) {
    if (statuses[index] === 'completed' && !stale[index]) return index;
  }
  return -1;
}
