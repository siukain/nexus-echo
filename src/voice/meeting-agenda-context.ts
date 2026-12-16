import {createRequire as agendaContextRequire} from 'node:module';
const __agendaContextNative=process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_MEETING_AGENDA_CONTEXT==='original'?null:(()=>{
  try{return agendaContextRequire(import.meta.url)('../../rust/meeting-agenda-context-rs/index.cjs');}
  catch(cause){throw new Error('No se pudo cargar el contexto Rust de pauta. Ejecuta npm run native:build.',{cause});}
})();
if(__agendaContextNative){
  // @ts-ignore The native façade rebinds the original function declaration.
  agendaCallContext=(agenda:Agenda|null,fallback:string)=>{
    // Compatibility for untyped callers: the original passes any falsy-agenda fallback by identity,
    // and ignores a non-string fallback for a real agenda without serializing its object/callbacks.
    if(typeof fallback!=='string'){if(!agenda)return fallback;return __agendaContextNative.agendaCallContext(agenda,'');}
    return __agendaContextNative.agendaCallContext(agenda,fallback);
  };
}import type { Agenda } from './meeting-review.js';

/** The call's saved agenda is canonical; never read a different call or mutable catalog file. */
export function agendaCallContext(agenda: Agenda | null, fallback: string): string {
  if (!agenda) return fallback;
  return [
    `Cliente: ${agenda.client}`,
    `Propósito: ${agenda.purpose}`,
    agenda.context.trim(),
    agenda.objectives.length ? 'Objetivos:\n' + agenda.objectives.map(o => `- [P${o.priority}] ${o.text}`).join('\n') : '',
  ].filter(Boolean).join('\n\n');
}
