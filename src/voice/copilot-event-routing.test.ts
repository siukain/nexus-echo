import {eventRegistry,eventTargets} from './copilot-event-routing.js';
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {CopilotEvents} from './copilot-events.js';
const connection=(write:(text:string)=>void)=>({destroyed:false,writableEnded:false,write}) as any;

test('event routing preserves duplicate membership, explicit unregistered targets and remove callbacks',()=>{
 const events=new CopilotEvents(),seen:string[]=[];
 const a=connection(()=>seen.push('a')),b=connection(()=>seen.push('b')),c=connection(()=>seen.push('c'));
 const remove=events.add(a);events.add(b);events.add(a);events.send({});assert.deepEqual(seen,['a','b']);
 seen.length=0;events.send({},c);assert.deepEqual(seen,['c']);seen.length=0;events.send({});assert.deepEqual(seen,['a','b']);
 assert.equal((remove as Function)(),true);assert.equal((remove as Function)(),false);events.add(a);assert.equal((remove as Function)(),true);
});

test('event routing retains live Set iteration during synchronous add/remove/readd',()=>{
 const events=new CopilotEvents(),seen:string[]=[];let once=false;
 let removeA:()=>void,removeB:()=>void;
 const c=connection(()=>seen.push('c'));
 const a=connection(()=>{seen.push('a');if(!once){once=true;removeB();removeA();events.add(c);events.add(a);}});
 const b=connection(()=>seen.push('b'));removeA=events.add(a);removeB=events.add(b);
 events.send({});assert.deepEqual(seen,['a','c','a']);
});

test('event routing cleans dead and throwing targets without losing other browsers',()=>{
 const events=new CopilotEvents(),seen:string[]=[];
 const dead=connection(()=>seen.push('dead'));dead.destroyed=true;
 const failed=connection(()=>{seen.push('failed');throw Error('closed');});
 const live=connection(()=>seen.push('live'));events.add(dead);events.add(failed);events.add(live);
 events.send({});events.send({});assert.deepEqual(seen,['failed','live','live']);
});

test('native event facade preserves special numbers and ignores surplus arguments',()=>{
 assert.deepEqual((eventRegistry as Function)([2,1,2],'add',2,999),[2,1]);
 const selected=(eventTargets as Function)([1],-0,999);assert.equal(Object.is(selected[0],-0),true);
 assert.deepEqual(eventRegistry([NaN,NaN],'remove',NaN),[]);
});
