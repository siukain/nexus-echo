import {test} from 'node:test';
import assert from 'node:assert/strict';
import {agendaCallContext} from './meeting-agenda-context.js';
const agenda={client:'Cliente',purpose:'tecnica' as const,context:' contexto ',objectives:[]};
test('agenda native facade preserves marker-shaped fallbacks and ignored extra arguments',()=>{
  assert.equal(agendaCallContext(null,'{"$utf16":[65]}'),'{"$utf16":[65]}');
  assert.equal(agendaCallContext(null,'\ud800'),'\ud800');
  const marker={$utf16:[65]};assert.equal((agendaCallContext as Function)(null,marker),marker);
  const ignored={toJSON(){throw Error('Fallback must not be inspected');}};
  assert.equal((agendaCallContext as Function)(agenda,ignored),'Cliente: Cliente\n\nPropósito: tecnica\n\ncontexto');
  assert.equal((agendaCallContext as Function)(agenda,'manual','extra'),agendaCallContext(agenda,'manual'));
  for(const absent of [null,undefined,false,0,''])assert.equal((agendaCallContext as Function)(absent,marker),marker);
});
test('agenda invalid marker objects preserve the original error and coercion order',()=>{
  assert.throws(()=>(agendaCallContext as Function)({$utf16:[65]},'fallback'),{name:'TypeError',message:"Cannot read properties of undefined (reading 'trim')"});
  assert.throws(()=>(agendaCallContext as Function)({...agenda,client:{toString:false},context:null},'fallback'),{name:'TypeError',message:'Cannot convert object to primitive value'});
});
