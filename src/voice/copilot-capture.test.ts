import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
import { randomUUID } from 'node:crypto';
import { setTimeout as delay } from 'node:timers/promises';

function runtime() {
  const data=new Map<string,any>();const sent:any[]=[];let fail=false;
  const clone=(value:any)=>value===undefined?value:structuredClone(value);
  const db={createObjectStore(){},transaction(){
    const tx:any={objectStore:()=>({
      put:(value:any)=>{data.set(value.id,clone(value));return{result:value.id};},
      delete:(key:string)=>{data.delete(key);return{result:undefined};},
      get:(key:string)=>({result:clone(data.get(key))}),getAll:()=>({result:[...data.values()].map(clone)}),
    })};setTimeout(()=>tx.oncomplete?.(),0);return tx;
  }};
  const context=vm.createContext({
    indexedDB:{open(){const r:any={result:db};setTimeout(()=>r.onsuccess?.(),0);return r;}},
    fetch:async(url:string,options:any)=>{sent.push({url,body:JSON.parse(options.body)});return{ok:url!=='/transcribe-chunk'||!fail,status:fail?502:204};},
    setTimeout,clearTimeout,setInterval,clearInterval,AbortController,Float32Array,Date,Promise,
    crypto:{randomUUID},errorEl:{textContent:''},activeCallId:'call-a',captureChunkMs:2500,captureMode:'whisper',
    encodeWAV:()=>new ArrayBuffer(16),arrayBufferToBase64:()=> 'test-wav',
    statusEl:{textContent:''},window:{addEventListener(){}},document:{getElementById:()=>({addEventListener(){}})},listening:false,
  });
  const source=readFileSync(new URL('./copilot-server.ts',import.meta.url),'utf8');
  vm.runInContext(source.slice(source.indexOf('const captureQueue = [];'),source.indexOf('\nasync function startMicCapture')),context);
  return{context,data,sent,setFail:(value:boolean)=>{fail=value;},run:(code:string)=>vm.runInContext(code,context)};
}

test('stale audio is transcribed instead of discarded and tail shorter than a second is saved',async()=>{
  const r=runtime();
  r.run(`const cap={ctx:{sampleRate:8000},samples:[new Float32Array(2000).fill(.1)],startMs:Date.now()-20000,tag:'cliente'};flushCapture(cap,true);`);
  await r.run('pendingWrites');await delay(30);
  const calls=r.sent.filter(x=>x.url==='/transcribe-chunk');assert.equal(calls.length,1);
  assert.equal(calls[0].body.audio,'test-wav');assert.equal(r.data.size,0);
});

test('failed audio persists and is retried with stable id; recovery never sends another call audio',async()=>{
  const r=runtime();r.setFail(true);
  r.run(`enqueueCapture({audio:'wav',callId:activeCallId,chunkStartMs:Date.now()-20000,chunkEndMs:Date.now(),speaker:'yo'});`);
  await r.run('pendingWrites');await delay(30);assert.equal(r.data.size,1);
  const id=[...r.data.keys()][0];assert.equal(r.sent.filter(x=>x.url==='/capture-gap').length,1);
  r.data.set('other',{id:'other',audio:'private-other',callId:'call-b',chunkStartMs:0,speaker:'cliente'});
  r.setFail(false);r.run('captureQueue.length=0');await r.run('recoverCaptureQueue()');await delay(30);
  const requests=r.sent.filter(x=>x.url==='/transcribe-chunk');assert.equal(requests.length,2);
  assert.equal(requests[0].body.id,id);assert.equal(requests[1].body.id,id);
  assert.equal(r.data.size,1);assert.ok(r.data.has('other'));
});

test('worklet acknowledged final samples are flushed before audio source closes',async()=>{
  const r=runtime();
  r.run(`const stopped={ctx:{sampleRate:8000,close:async()=>{if(stopped.samples.length)throw Error('unflushed');}},
    samples:[],startMs:Date.now(),tag:'cliente',interval:null,
    source:{disconnect(){},_stream:{getTracks:()=>[{stop(){}}]}},
    processor:{disconnect(){},port:{postMessage(){stopped.samples.push(new Float32Array(20).fill(.1));stopped.flushDone();}}}};`);
  await r.run('stopCapture(stopped)');await r.run('pendingWrites');await delay(30);
  assert.equal(r.sent.filter(x=>x.url==='/transcribe-chunk').length,1);assert.equal(r.run('stopped.ctx'),null);
});

test('delayed timer splits accumulated audio into transcribable blocks without omission',async()=>{
  const r=runtime();
  r.run(`const delayed={ctx:{sampleRate:8000},samples:[new Float32Array(168000).fill(.1)],startMs:10000,tag:'cliente'};flushCapture(delayed,true);`);
  await r.run('pendingWrites');await delay(50);
  const chunks=r.sent.filter(x=>x.url==='/transcribe-chunk').map(x=>x.body);
  assert.equal(chunks.length,3);
  assert.deepEqual(chunks.map(c=>c.chunkEndMs-c.chunkStartMs),[10000,10000,1000]);
  assert.equal(chunks[0].chunkStartMs,10000);assert.equal(chunks[2].chunkEndMs,31000);
});

test('cancelled startup releases selected display even before audio capture is wired',async()=>{
 const h=runtime();h.run("globalThis.stopped=0;globalThis.cap={ctx:null,displayStream:{getTracks:()=>[{stop(){globalThis.stopped++;}}]}};");await h.run('stopCapture(cap)');assert.equal(h.run('stopped'),1);assert.equal(h.run('cap.displayStream'),null);
});
