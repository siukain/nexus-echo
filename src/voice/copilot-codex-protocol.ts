import {createRequire as protocolRequire} from 'node:module';
const nativeProtocol=process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_COPILOT_CODEX_PROTOCOL==='original'
 ? null : (()=>{try{return protocolRequire(import.meta.url)('../../rust/copilot-codex-protocol-rs/index.cjs');}catch(cause){throw new Error('No se pudo cargar el protocolo Rust. Ejecuta npm run native:build.',{cause});}})();
if(nativeProtocol){
 // @ts-ignore The native façade rebinds the original declaration behind its public signature.
 codexEventText=(input:unknown)=>nativeProtocol.codexEventText(input);
}/** Pure Codex event contract; JSON parsing remains at the V8 boundary in the caller. */
export function codexEventText(input: unknown): string | null {
  const event = input as {type?: unknown; item?: {type?: unknown; text?: unknown}};
  if (event.type === 'error' || event.type === 'turn.failed') throw new Error('Codex no pudo completar el análisis; revisa sesión o límites de ChatGPT.');
  if (event.type === 'item.completed' && event.item?.type === 'agent_message' && typeof event.item.text === 'string') return event.item.text;
  return null;
}
