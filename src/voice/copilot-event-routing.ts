import {createRequire as eventRequire} from 'node:module';
const nativeEvents=process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_COPILOT_EVENT_ROUTING==='original'
 ? null : (()=>{try{return eventRequire(import.meta.url)('../../rust/copilot-event-routing-rs/index.cjs');}catch(cause){throw new Error('No se pudo cargar el registro SSE Rust. Ejecuta npm run native:build.',{cause});}})();
if(nativeEvents){
 // @ts-ignore The native façade rebinds the original declarations behind their public signatures.
 eventRegistry=(registry:number[],action:'add'|'remove',id:number)=>nativeEvents.eventRegistry(registry,action,id);
 // @ts-ignore The native façade rebinds the original declarations behind their public signatures.
 eventTargets=(registry:number[],explicitId:number|undefined)=>nativeEvents.eventTargets(registry,explicitId);
}/** Ordered numeric registry; Node retains object handles and live Set iteration for I/O. */
export function eventRegistry(registry: number[], action: 'add'|'remove', id: number): number[] {
  const members = new Set(registry);
  if (action === 'add') members.add(id); else members.delete(id);
  return [...members];
}
export function eventTargets(registry: number[], explicitId: number | undefined): number[] {
  return explicitId === undefined ? [...registry] : [explicitId];
}
