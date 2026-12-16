import {test} from 'node:test';
import assert from 'node:assert/strict';
import {parseCodexText} from './copilot-codex.js';
import {codexEventText} from './copilot-codex-protocol.js';

test('Codex native protocol preserves error class, error text and ordered processing',()=>{
 const failed='{"type":"turn.failed"}';
 assert.throws(()=>parseCodexText(failed+'\nmalformed-json'),{name:'Error',message:'Codex no pudo completar el análisis; revisa sesión o límites de ChatGPT.'});
 assert.throws(()=>parseCodexText('null'),{name:'TypeError',message:"Cannot read properties of null (reading 'type')"});
 let original:unknown;try{JSON.parse('malformed-json');}catch(error){original=error;}
 assert.throws(()=>parseCodexText('malformed-json'),{name:(original as Error).name,message:(original as Error).message});
});

test('Codex native protocol keeps UTF16 and ignores marker-shaped objects',()=>{
 const message=(text:unknown)=>JSON.stringify({type:'item.completed',item:{type:'agent_message',text}});
 assert.equal(parseCodexText(message(' \ud800😀\ufeff ')), '\ud800😀');
 assert.equal(codexEventText({type:'item.completed',item:{type:'agent_message',text:{$utf16:[65]}}}),null);
 assert.equal(codexEventText({type:'item.completed',item:{type:'agent_message',text:''}}),'');
 assert.equal((codexEventText as Function)({type:'item.completed',item:{type:'agent_message',text:'hola'}},123),'hola');
});
