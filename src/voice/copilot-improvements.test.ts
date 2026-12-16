import test from 'node:test';
import assert from 'node:assert/strict';
import OpenAI from 'openai';
import { Response } from 'node-fetch';
import { OpenAIBrain } from './copilot-openai.js';
import { CopilotEvents } from './copilot-events.js';
import { MeetingReviewStore } from './meeting-review-store.js';
import { mkdtempSync, rmSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { randomUUID } from 'node:crypto';
import vm from 'node:vm';
const sse=(body:string)=>new globalThis.Response(body,{headers:{'Content-Type':'text/event-stream'}}) as unknown as Response;

test('OpenAI uses Responses, no storage or retries, reports actual model and usage', async () => {
  let calls=0;
  const client=new OpenAI({apiKey:'test-not-a-real-key',fetch:async(url,options)=>{
    calls++;assert.equal(String(url),'https://api.openai.com/v1/responses');
    const body=JSON.parse(String(options?.body));
    assert.equal(body.store,false);assert.equal(body.input,'consulta');
    assert.equal(body.instructions,'instrucciones');assert.equal(body.model,'deep-model');
    return new Response(JSON.stringify({id:'resp_test',object:'response',status:'completed',model:'actual-model',
      output:[{type:'message',role:'assistant',content:[{type:'output_text',text:'respuesta',annotations:[]}]}],
      usage:{input_tokens:10,output_tokens:4,total_tokens:14}}),{headers:{'Content-Type':'application/json'}});
  }});
  assert.deepEqual(await new OpenAIBrain(client,'fast-model','deep-model').run('consulta','instrucciones',undefined,true),
    {text:'respuesta',model:'actual-model',inputTokens:10,outputTokens:4});assert.equal(calls,1);
});

test('OpenAI failures are sanitized without retry or provider fallback; missing key and abort do not call API', async()=>{
  let calls=0;
  const client=new OpenAI({apiKey:'test',fetch:async()=>{calls++;return new Response(JSON.stringify({error:{message:'SECRET diagnostic',type:'error'}}),{status:429,headers:{'Content-Type':'application/json'}});}});
  await assert.rejects(new OpenAIBrain(client,'test').run('private transcript','test'),/límite o saldo/);assert.equal(calls,1);
  await assert.rejects(new OpenAIBrain(null,'test').run('test','test'),/OPENAI_API_KEY/);
  const c=new AbortController();c.abort();await assert.rejects(new OpenAIBrain(client,'test').run('test','test',c.signal),/cancelado/);assert.equal(calls,1);
});

test('OpenAI rejects incomplete text rather than presenting a truncated answer',async()=>{
  const client=new OpenAI({apiKey:'test',fetch:async()=>new Response(JSON.stringify({status:'incomplete',output:[],output_text:'partial'}),{headers:{'Content-Type':'application/json'}})});
  await assert.rejects(new OpenAIBrain(client,'test').run('test','test'),/No se cambió/);
});

test('fast streaming uses Terra none effort and returns complete text without SDK convenience field',async()=>{
  const deltas:string[]=[];
  const client=new OpenAI({apiKey:'test',fetch:async(_url,options)=>{
    const body=JSON.parse(String(options?.body));
    assert.equal(body.reasoning.effort,'none');assert.equal(body.stream,true);assert.equal(body.max_output_tokens,650);
    const events=[{type:'response.output_text.delta',delta:'Una pregunta '},{type:'response.output_text.delta',delta:'con contexto.'},
      {type:'response.completed',response:{status:'completed',model:'gpt-6.1-terra',output:[],usage:{input_tokens:100,output_tokens:10}}}];
    return sse(events.map(e=>'data: '+JSON.stringify(e)+'\n\n').join(''));
  }});
  const result=await new OpenAIBrain(client,'gpt-6.1-terra').run('pauta + historia','instrucciones',undefined,false,(_delta,text)=>deltas.push(text));
  assert.equal(result.text,'Una pregunta con contexto.');assert.equal(result.inputTokens,100);
  assert.equal(typeof result.firstTokenMs,'number');assert.deepEqual(deltas,['Una pregunta ','Una pregunta con contexto.']);
});

test('streamed partial output cannot be returned as a completed recommendation after failure',async()=>{
  const client=new OpenAI({apiKey:'test',fetch:async()=>sse(
    'data: '+JSON.stringify({type:'response.output_text.delta',delta:'Texto incompleto'})+'\n\n'+
    'data: '+JSON.stringify({type:'response.incomplete',response:{status:'incomplete'}})+'\n\n')});
  await assert.rejects(new OpenAIBrain(client,'gpt-6.1-terra').run('contexto','instrucciones',undefined,false,()=>{}),/No se cambió/);
});

test('cancellation interrupts an in-flight OpenAI request',async()=>{
  let launched!:()=>void;const started=new Promise<void>(resolve=>{launched=resolve;});
  const client=new OpenAI({apiKey:'test',fetch:async(_url,options)=>{
    launched();return new Promise<never>((_resolve,reject)=>{
      options!.signal!.addEventListener('abort',()=>reject(new Error('transport aborted')),{once:true});
    });
  }});
  const controller=new AbortController();const pending=new OpenAIBrain(client,'test').run('test','test',controller.signal);
  await started;controller.abort();await assert.rejects(pending,/cancelado/);
});

test('SSE second tab does not steal first tab updates; snapshots are private and disconnect is isolated',()=>{
  const bus=new CopilotEvents();const first:string[]=[];const second:string[]=[];
  const client=(messages:string[])=>({write:(text:string)=>messages.push(text),destroyed:false,writableEnded:false}) as any;
  const a=client(first),b=client(second);bus.add(a);const remove=bus.add(b);
  bus.send({snapshot:true},b);assert.equal(first.length,0);bus.send({advice:'x'});
  assert.equal(first.length,1);assert.equal(second.length,2);remove();bus.send({advice:'y'});
  assert.equal(first.length,2);assert.equal(second.length,2);
});

test('capture gaps persist, deduplicate and invalidate old reviews without changing transcript',()=>{
  const root=mkdtempSync(join(tmpdir(),'copilot-gaps-'));try{
    const store=new MeetingReviewStore(join(root,'data'),join(root,'Pautas'));const id=randomUUID();
    const gap={id:'gap-1',startMs:10,endMs:20,channel:'cliente',reason:'desconexión'};
    store.captureGap(id,gap);store.captureGap(id,gap);
    const state=store.load(id);assert.equal(state.captureGaps.length,1);assert.equal(state.transcriptVersion,1);
    assert.equal(state.segments.length,0);assert.match(state.coverage,/incompleta.*desconexión/);
    assert.throws(()=>store.captureGap(id,{...gap,id:'bad',endMs:0}));
  }finally{rmSync(root,{recursive:true,force:true});}
});

test('audio worklet flush includes the final sub-batch before acknowledging stop',()=>{
  let Processor:any;const messages:any[]=[];
  vm.runInNewContext(readFileSync(new URL('./copilot-audio-worklet.js',import.meta.url),'utf8'),{
    AudioWorkletProcessor:class{port={postMessage:(m:any)=>messages.push(m),onmessage:null};},
    registerProcessor:(_name:string,klass:any)=>{Processor=klass;},Float32Array,
  });
  const processor=new Processor();processor.process([[new Float32Array([.2,.3,.4])]]);
  assert.equal(messages.length,0);processor.port.onmessage({data:{flush:'stop-1'}});
  assert.equal(messages[0].samples.length,3);assert.equal(messages[1].flushed,'stop-1');
});
