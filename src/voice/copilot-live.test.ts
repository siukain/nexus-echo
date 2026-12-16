import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Readable } from 'node:stream';
import type { IncomingMessage,ServerResponse } from 'node:http';
import { Script, createContext } from 'node:vm';
import { LiveLab,liveRequestAllowed,liveSessionPayload } from './copilot-live.js';
import { liveLabPage } from './copilot-live-ui.js';
const origin='http://localhost:3003';
function request(body:unknown={},headers:Record<string,string>={origin,host:'localhost:3003'}) {return Object.assign(Readable.from([JSON.stringify(body)]),{method:'POST',headers,socket:{remoteAddress:'127.0.0.1'}}) as unknown as IncomingMessage;}
async function call(lab:LiveLab,body:unknown,headers?:Record<string,string>){let code=0,output='';const res={setHeader(){},writeHead(status:number){code=status;},end(text:string){output=text;}} as unknown as ServerResponse;await lab.handle(request(body,headers),res,'/live-lab/session',origin);return {code,body:JSON.parse(output)};}
const body={sdp:'v=0\r\no=test',text:'Prueba ficticia',includeAgenda:false};
function browserHarness() {
  const listeners:Record<string,()=>void>={};const storage=new Map<string,string>();
  const elements=new Map<string,any>();
  for(const id of ['start','stop','export','metrics','status','clock','transcript','output','fixture','mic','text','agenda'])elements.set(id,{textContent:'',value:id==='text'?'Fragmento ficticio':'',files:[],checked:false,disabled:false,addEventListener(){},play:async()=>{}});
  let calls=0;let complete:(value:unknown)=>void=()=>{};const peers:any[]=[];
  class Peer {
    iceGatheringState='complete';localDescription={sdp:'v=0\r\no=test'};connectionState='new';answer=false;
    channel={readyState:'connecting',sent:[] as string[],send(text:string){this.sent.push(text);},close(){}};
    constructor(){peers.push(this);}addTrack(){}createDataChannel(){return this.channel;}async createOffer(){return {type:'offer',sdp:'v=0'};}async setLocalDescription(){}async setRemoteDescription(){this.answer=true;}close(){}addEventListener(){}
  }
  class AudioContext {async resume(){}async close(){}createMediaStreamDestination(){return {stream:{getAudioTracks:()=>[],getTracks:()=>[]}};}createOscillator(){return {connect:()=>({connect(){}}),start(){}};}createGain(){return {gain:{value:0}};}}
  const context=createContext({document:{getElementById:(id:string)=>elements.get(id)},localStorage:{setItem:(k:string,v:string)=>storage.set(k,v),getItem:(k:string)=>storage.get(k)},window:{addEventListener:(name:string,fn:()=>void)=>listeners[name]=fn},RTCPeerConnection:Peer,AudioContext,AbortController,AbortSignal,performance,Date,JSON,setTimeout,clearTimeout,setInterval,clearInterval,fetch:()=>{calls++;return new Promise(resolve=>complete=resolve);}});
  new Script(liveLabPage.match(/<script>([\s\S]*)<\/script>/)![1]).runInContext(context);
  return {elements,peers,listeners,calls:()=>calls,complete:()=>complete({ok:true,json:async()=>({session:{id:'live_test'},transport:{sdp:'answer'}})})};
}
test('stop during HTTP preserves late answer, closes on started and blocks restart until finalization',async()=>{
  const h=browserHarness();const running=h.elements.get('start').onclick();await new Promise(r=>setImmediate(r));assert.equal(h.calls(),1);
  h.elements.get('stop').onclick();await h.elements.get('start').onclick();assert.equal(h.calls(),1);
  h.complete();await running;assert.equal(h.peers[0].answer,true);
  const channel=h.peers[0].channel;channel.readyState='open';channel.onmessage({data:JSON.stringify({type:'session.started'})});assert.equal(JSON.parse(channel.sent[0]).type,'session.close');
  channel.onmessage({data:JSON.stringify({type:'session.closed',usage:{seconds:2},reason:'close_requested'})});
  const before=h.elements.get('metrics').textContent;h.listeners.pagehide();assert.equal(h.elements.get('metrics').textContent,before);assert.match(before,/confirmed/);
});
test('cancel before HTTP prevents creation and permits a clean next attempt',async()=>{
  const h=browserHarness();const first=h.elements.get('start').onclick();h.elements.get('stop').onclick();await first;assert.equal(h.calls(),0);
  const second=h.elements.get('start').onclick();await new Promise(r=>setImmediate(r));assert.equal(h.calls(),1);h.complete();await second;
  const channel=h.peers[1].channel;channel.readyState='open';channel.onmessage({data:JSON.stringify({type:'session.started'})});h.elements.get('stop').onclick();channel.onmessage({data:JSON.stringify({type:'session.closed',usage:{seconds:1}})});
});
test('browser script parses; uses documented lifecycle and no API key',()=>{new Script(liveLabPage.match(/<script>([\s\S]*)<\/script>/)![1]);assert.ok(liveLabPage.includes("type:'session.close'"));assert.ok(liveLabPage.includes("e.type==='session.closed'"));assert.ok(!liveLabPage.includes('OPENAI_API_KEY'));assert.ok(!liveLabPage.includes("type:'session.start'"));});
test('loopback, Host and exact Origin required before paid request',async()=>{let count=0;const lab=new LiveLab(()=>'',async()=>{count++;return new Response();},()=> 'test');assert.equal((await call(lab,body,{host:'localhost:3003',origin:'https://evil.test'})).code,403);assert.equal(count,0);const req=request();req.socket.remoteAddress;assert.equal(liveRequestAllowed({...req,socket:{remoteAddress:'192.168.1.2'}} as IncomingMessage,origin),false);});
test('valid REST session strips secret fields, includes context only by explicit opt-in, throttles duplicates',async()=>{const sent:unknown[]=[];const mock=(async(_url,init)=>{sent.push(JSON.parse(String(init?.body)));return Response.json({session:{id:'live_opaque',secret:'not-returned'},transport:{sdp:'answer'},secret:'not-returned'},{status:201});}) as typeof fetch;const lab=new LiveLab(()=>'Pauta privada',mock,()=> 'test');const result=await call(lab,body);assert.equal(result.code,201);assert.deepEqual(result.body,{session:{id:'live_opaque'},transport:{type:'webrtc',sdp:'answer'}});assert.ok(!JSON.stringify(sent).includes('Pauta privada'));assert.equal((await call(lab,body)).code,429);const payload=liveSessionPayload(body.sdp,'confirmada',body.text);assert.equal(payload.session.delegation.responses.model,'gpt-6.1-terra');assert.deepEqual(payload.session.delegation.responses.tools,[]);assert.match(payload.session.delegation.responses.instructions,/confirmada/);});
test('missing key, malformed request, upstream errors and network failure never fallback',async()=>{let count=0;const mock=(async()=>{count++;return Response.json({error:{message:'secret upstream detail'}},{status:403});}) as typeof fetch;assert.equal((await call(new LiveLab(()=>'',mock,()=>undefined),body)).code,503);assert.equal((await call(new LiveLab(()=>'',mock,()=> 'test'),{...body,sdp:'bad'})).code,400);assert.equal(count,0);const denied=await call(new LiveLab(()=>'',mock,()=> 'test'),body);assert.equal(denied.body.upstreamStatus,403);assert.ok(!JSON.stringify(denied).includes('secret upstream'));assert.equal(count,1);const failed=await call(new LiveLab(()=>'',async()=>{throw Error('secret');},()=> 'test'),body);assert.equal(failed.code,400);assert.ok(!JSON.stringify(failed).includes('secret'));});
