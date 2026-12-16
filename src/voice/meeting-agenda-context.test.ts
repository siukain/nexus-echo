import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { randomUUID } from 'node:crypto';
import http from 'node:http';
import { agendaCallContext } from './meeting-agenda-context.js';
import { MeetingReviewStore } from './meeting-review-store.js';
import { MeetingReviewAPI } from './meeting-review-api.js';

test('agenda context survives reload, keeps full objectives, and never rereads a changed catalog', () => {
  const root = mkdtempSync(join(tmpdir(), 'agenda-context-'));
  try {
    const store = new MeetingReviewStore(join(root, 'data'), join(root, 'Pautas'));
    const id = randomUUID();
    const agenda = { client:'Cliente A', purpose:'tecnica', context:'Evaluar integración', objectives:[{id:'a',text:'Confirmar restricciones',priority:1}] };
    store.agenda(id, agenda);
    const reloaded = new MeetingReviewStore(join(root,'data'), join(root,'Pautas'));
    const context = agendaCallContext(reloaded.load(id).agenda, 'manual antiguo');
    assert.match(context, /Cliente A/);assert.match(context, /tecnica/);assert.match(context, /Evaluar integración/);assert.match(context, /P1.*Confirmar restricciones/);
    assert.equal(agendaCallContext(reloaded.load(randomUUID()).agenda, 'manual sin pauta'), 'manual sin pauta');
    writeFileSync(join(root,'Pautas','cliente-a.json'), JSON.stringify({...agenda,context:'catálogo cambiado'}));
    assert.equal(agendaCallContext(reloaded.load(id).agenda,''),context);
  } finally { rmSync(root,{recursive:true,force:true}); }
});

test('select/save/unique auto sync only the live call; historical GET and ambiguous auto do not', async () => {
  const root=mkdtempSync(join(tmpdir(),'agenda-api-'));
  const store=new MeetingReviewStore(join(root,'data'),join(root,'Pautas'));
  const current=randomUUID(); const history=randomUUID(); const synced:string[]=[];
  const agenda={client:'Cliente A',purpose:'seguimiento',context:'Contexto correcto',objectives:[]};
  writeFileSync(join(root,'Pautas','cliente-a.json'),JSON.stringify(agenda));
  const api=new MeetingReviewAPI(store,async()=>{throw Error('No model calls');},()=>{},undefined,id=>synced.push(id));
  const server=http.createServer(async(req,res)=>{await api.handle(req,res,new URL(req.url!,'http://localhost').pathname,current);});
  await new Promise<void>(r=>server.listen(0,'127.0.0.1',r));
  const base='http://127.0.0.1:'+(server.address() as {port:number}).port;
  const post=async(id:string,action:string,body:unknown)=>{const response=await fetch(`${base}/meeting-review/${id}/${action}`,{method:'POST',body:JSON.stringify(body)});assert.equal(response.status,200);return response.json();};
  try {
    await post('current','select',{name:'cliente-a.json'});assert.deepEqual(synced,[current]);
    await post(history,'select',{name:'cliente-a.json'});await fetch(`${base}/meeting-review/${history}`);assert.equal(synced.length,1);
    await post('current','agenda',{...agenda,client:'Cliente B',context:'Versión nueva'});assert.equal(synced.length,2);
    // No agenda on a new live call: a unique match loads and syncs.
    store.delete(current);await post('current','auto',{client:'Cliente A'});assert.equal(synced.length,3);
    store.delete(current);writeFileSync(join(root,'Pautas','cliente-a-2.json'),JSON.stringify(agenda));
    const result=await post('current','auto',{client:'Cliente A'});assert.equal(result.loaded,false);assert.equal(store.load(current).agenda,null);assert.equal(synced.length,3);
  } finally { await new Promise<void>(r=>server.close(()=>r()));rmSync(root,{recursive:true,force:true}); }
});
