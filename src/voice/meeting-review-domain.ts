import {createRequire as reviewDomainRequire} from 'node:module';
const __reviewDomainNative=process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_MEETING_REVIEW_DOMAIN==='original'?null:(()=>{
  try{return reviewDomainRequire(import.meta.url)('../../rust/meeting-review-domain-rs/index.cjs');}
  catch(cause){throw new Error('No se pudo cargar el dominio Rust de revisión. Ejecuta npm run native:build.',{cause});}
})();
if(__reviewDomainNative){
  // @ts-ignore The native façade rebinds the original function declaration.
  partitionSegmentIndexes=(lengths:number[])=>__reviewDomainNative.partitionSegmentIndexes(lengths);
}/** Pure partition policy. Indices preserve the caller's segment objects and IDs. */
export function partitionSegmentIndexes(lengths: number[]): number[][] {
  const blocks: number[][] = [];
  let block: number[] = [];
  let size = 0;
  for (let i = 0; i < lengths.length; i++) {
    if (size + lengths[i] > 24000 && block.length) {
      blocks.push(block); block = []; size = 0;
    }
    block.push(i); size += lengths[i];
  }
  blocks.push(block);
  return blocks;
}
