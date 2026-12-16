import test from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import { Script } from 'node:vm';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { CredentialSettings } from './copilot-settings.js';

test('local credential CRUD does not return secrets and enforces origin, host and input', async () => {
  const root=mkdtempSync(join(tmpdir(),'copilot-settings-')); const settings=new CredentialSettings(root);
  let origin=''; const server=http.createServer((req,res)=>void settings.handle(req,res,new URL(req.url!,origin).pathname,origin));
  await new Promise<void>(r=>server.listen(0,'127.0.0.1',r)); const port=(server.address() as {port:number}).port; origin=`http://127.0.0.1:${port}`;
  const request=(method:string,body?:unknown, headers:Record<string,string>={})=>fetch(`http://127.0.0.1:${port}/settings/credentials`,{method,headers:{host:`127.0.0.1:${port}`,origin,'content-type':'application/json',...headers},body:body===undefined?undefined:JSON.stringify(body)});
  try {
    const page = await (await fetch(origin+'/settings',{headers:{origin}})).text(); new Script(page.match(/<script>([\s\S]*?)<\/script>/)![1]); assert.ok(page.includes('Ollama local'));
    const secret='fictional-key-123';
    assert.equal((await request('POST',{provider:'openai',value:secret},{origin:'https://evil.invalid'})).status,403);
    const badHost = await new Promise<number>(resolve => { const req=http.request(origin+'/settings/credentials',{method:'POST',headers:{host:'evil.invalid',origin,'content-type':'application/json'}},res=>{res.resume();resolve(res.statusCode!);}); req.end(JSON.stringify({provider:'openai',value:secret})); }); assert.equal(badHost,403);
    assert.equal((await request('POST',{provider:'openai',value:'bad\nvalue'})).status,400);
    assert.equal((await request('POST',{provider:'unknown',value:secret})).status,400);
    assert.equal((await request('POST',{provider:'openai',value:secret})).status,200);
    assert.ok(readFileSync(join(root,'.env.credentials'),'utf8').includes(secret));
    const state=await (await request('GET')).text(); assert.ok(!state.includes(secret)); assert.equal(JSON.parse(state).openai.saved,true);
    assert.equal((await request('POST',{provider:'openai',value:'replacement-key'})).status,200);
    const previous=process.env.OPENAI_API_KEY; try {settings.load(); assert.equal(process.env.OPENAI_API_KEY,'replacement-key');} finally {if(previous===undefined)delete process.env.OPENAI_API_KEY;else process.env.OPENAI_API_KEY=previous;}
    assert.equal((await request('POST',{provider:'openrouter',value:'other-fake-key'})).status,200);
    assert.equal((await request('POST',{provider:'openai',value:null})).status,200);
    const after=JSON.parse(readFileSync(join(root,'.env.credentials'),'utf8')); assert.equal(after.openai,undefined); assert.equal(after.openrouter,'other-fake-key');
  } finally {await new Promise<void>(r=>server.close(()=>r()));rmSync(root,{recursive:true,force:true});}
});

test('model settings validate, persist and load after restart without exposing credentials', async () => {
  const root=mkdtempSync(join(tmpdir(),'copilot-models-')); const settings=new CredentialSettings(root);
  const old=process.env.COPILOT_OLLAMA_MODEL; process.env.COPILOT_OLLAMA_MODEL='old-local:1b';
  let origin=''; const server=http.createServer((req,res)=>void settings.handle(req,res,new URL(req.url!,origin).pathname,origin));
  await new Promise<void>(r=>server.listen(0,'127.0.0.1',r)); const port=(server.address() as {port:number}).port; origin=`http://127.0.0.1:${port}`;
  const call=(method:string,body?:unknown,extra:Record<string,string>={})=>fetch(origin+'/settings/models',{method,headers:{origin,'content-type':'application/json',...extra},body:body===undefined?undefined:JSON.stringify(body)});
  try {
    assert.equal((await call('POST',{field:'ollama',value:'qwen3:4b'},{origin:'https://evil.invalid'})).status,403);
    for(const body of [{field:'other',value:'qwen3:4b'},{field:'ollama',value:'--bad'},{field:'ollama',value:'model\nnext'},{field:'ollama',value:''}])assert.equal((await call('POST',body)).status,400);
    assert.equal((await call('POST',{field:'kokoroSpeed',value:'9'})).status,400);
    assert.equal((await call('POST',{field:'transcriptionMode',value:'invalid'})).status,400);
    assert.equal((await call('POST',{field:'kokoroSpeed',value:'1.25'})).status,200);
    assert.equal((await call('POST',{field:'whisperModel',value:'large-v3'})).status,200);
    assert.equal((await call('POST',{field:'live',value:'gpt-live-1.1'})).status,200);
    assert.equal((await call('POST',{field:'ollama',value:'qwen3:4b'})).status,200);
    assert.equal((await call('POST',{field:'openrouter',value:'provider/model-v2'})).status,200);
    assert.equal((await call('POST',{changes:{brain:'ollama',ollamaDeep:'gemma3:4b'}})).status,200);
    assert.equal((await call('POST',{changes:{brain:'bad-provider',ollamaDeep:'other:4b'}})).status,400);
    const state=await (await call('GET')).json();
    assert.equal(state.brain.saved,'ollama');
    assert.equal(state.ollamaDeep.saved,'gemma3:4b');
   assert.equal(state.ollama.saved,'qwen3:4b');assert.equal(state.ollama.active,'old-local:1b');
    assert.equal(process.env.COPILOT_OLLAMA_MODEL,'old-local:1b');
    const oldRouter=process.env.COPILOT_OR_MODEL;const oldBrain=process.env.COPILOT_BRAIN;const oldDeep=process.env.COPILOT_OLLAMA_DEEP_MODEL;try{new CredentialSettings(root).load();assert.equal(process.env.COPILOT_OLLAMA_MODEL,'qwen3:4b');assert.equal(process.env.COPILOT_OR_MODEL,'provider/model-v2');}finally{if(oldBrain===undefined)delete process.env.COPILOT_BRAIN;else process.env.COPILOT_BRAIN=oldBrain;if(oldDeep===undefined)delete process.env.COPILOT_OLLAMA_DEEP_MODEL;else process.env.COPILOT_OLLAMA_DEEP_MODEL=oldDeep;if(oldRouter===undefined)delete process.env.COPILOT_OR_MODEL;else process.env.COPILOT_OR_MODEL=oldRouter;}
    assert.equal((await call('POST',{field:'ollama',value:null})).status,200);const saved=JSON.parse(readFileSync(join(root,'.env.models'),'utf8'));assert.equal(saved.ollama,undefined);assert.equal(saved.kokoroSpeed,'1.25');assert.equal(saved.whisperModel,'large-v3');assert.equal(saved.live,'gpt-live-1.1');
  } finally {if(old===undefined)delete process.env.COPILOT_OLLAMA_MODEL;else process.env.COPILOT_OLLAMA_MODEL=old;await new Promise<void>(r=>server.close(()=>r()));rmSync(root,{recursive:true,force:true});}
});
