import {test} from 'node:test';
import assert from 'node:assert/strict';
import {query,parseCalendar} from './integrations.mjs';

test('ICS unfolds text, ignores alarms and cancelled events, retains time zone',()=>{
  const events=parseCalendar('BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nSUMMARY:Reunión\\, Equi\r\n po\r\nDTSTART;TZID=America/Santiago:20260310T093000\r\nBEGIN:VALARM\r\nSUMMARY:no\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nSTATUS:CANCELLED\r\nSUMMARY:Otra\r\nDTSTART:20260311\r\nEND:VEVENT\r\nEND:VCALENDAR');
  assert.deepEqual(events,[{name:'Reunión, Equipo',kind:'event',start:'2026-03-10 09:30 America/Santiago'}]);
  assert.throws(()=>parseCalendar('A'.repeat(2_000_001)));
});
for (const [provider,host,payload] of [
  ['google','www.googleapis.com',{items:[{summary:'Demo', start:{date:'2026-01-01'}},{summary:'Cancel',status:'cancelled'}]}],
  ['outlook','graph.microsoft.com',{value:[{subject:'Demo',start:{dateTime:'2026-01-01',timeZone:'UTC'}}]}],
  ['hubspot','api.hubapi.com',{results:[{properties:{name:'Demo'}}]}],
  ['salesforce','example.my.salesforce.com',{records:[{Name:'Demo'}]}]
]) test(provider+' · solo lectura y sin credenciales en URL', async()=>{
  const env={NEXUS_SALESFORCE_HOST:host,['NEXUS_'+provider.toUpperCase()+'_TOKEN']:'fake-test-value'};
  const {rows}=await query(provider,env,async(url,opts)=>{
    assert.equal(url.hostname,host);
    assert.equal(url.protocol,'https:');
    assert.equal(opts.redirect,'error');
    assert.equal(opts.method,'GET');
    assert.equal(opts.headers.Authorization,'Bearer fake-test-value');
    assert.ok(!url.href.includes('fake-test-value'));
    return {ok:true,json:async()=>payload};
  });
  assert.deepEqual(rows.map(r=>r.name),['Demo']);
  assert.deepEqual(await query(provider,env,async()=>({ok:false,status:401})),{error:'HTTP 401'});
});
test('rejects unknown endpoints and missing credentials before fetch',async()=>{
  await assert.rejects(query('salesforce',{NEXUS_SALESFORCE_HOST:'a.my.salesforce.com.other.test'}),/HOST/);
  await assert.rejects(query('google',{}),/TOKEN/);
});

test('historial omite carpetas vacías y ordena grabaciones por fecha',async t=>{
  const {loadSource}=await import('./integrations.mjs');
  const {mkdtempSync,rmSync,mkdirSync,writeFileSync}=await import('node:fs');
  const {join}=await import('node:path');
  const {tmpdir}=await import('node:os');
  const profile=mkdtempSync(join(tmpdir(),'echo-history-'));
  t.after(()=>rmSync(profile,{recursive:true,force:true}));
  const input={provider:'history',profile};
  assert.deepEqual((await loadSource(input)).rows,[]);
  const ids=['00000001700000000000-000','00000001700000002000-000','00000001700000003000-000','other'];
  for(const id of ids) {
    const folder=join(profile,'recordings',id);
    mkdirSync(folder,{recursive:true});
    if(id!==ids[2]) writeFileSync(join(folder,'manifest.json'),'{}');
  }
  assert.deepEqual((await loadSource(input)).rows.map(row=>row.id),[ids[1],ids[0]]);
});

test('inicio ordena las horas de ICS, Google y Outlook en la misma escala', async()=>{
  const {calendarTime}=await import('./integrations.mjs');
  const ms=Date.parse('2027-01-15T14:00Z');
  for(const value of ['2027-01-15 14:00 UTC','2027-01-15 11:00 America/Santiago','2027-01-15T14:00:00.0000000 UTC','2027-01-15T11:00:00-03:00']) assert.equal(calendarTime(value),ms);
  assert.equal(calendarTime('sin fecha'),null);
});

for(const provider of ['hubspot','salesforce']) test(provider+' · nota con destino y autorización explícitos', async()=>{
  const {publishNote}=await import('./integrations.mjs');
  const hub=provider==='hubspot', id=hub?'512':'001000000000001';
  const env={NEXUS_SALESFORCE_HOST:'test.my.salesforce.com',['NEXUS_'+provider.toUpperCase()+'_TOKEN']:'synthetic'};
  const data=hub?{results:[{id,properties:{name:'Demo'}}]}:{records:[{Id:id,Name:'Demo'}]};
  const {rows:[target]}=await query(provider,env,async()=>({ok:true,json:async()=>data}));
  const input={provider,target,body:'Demo <a>',approved:true};
  const calls=[];
  const mock=async(url,opts)=>{
    calls.push({url,...opts});
    return {ok:true,json:async()=>opts.method==='GET'?{results:[{label:null,category:'HUBSPOT_DEFINED',typeId:77}]}:{id:'created'}};
  };
  for(const change of [{approved:false},{target:{...target,name:'Otra'}},{body:' '}])
    assert.ok((await publishNote({...input,...change},env,mock)).error);
  assert.equal(calls.length,0);
  assert.deepEqual(await publishNote(input,env,mock),{id:'created'});
  assert.equal(calls.filter(c=>c.method==='POST').length,1);
  const post=calls.at(-1), body=JSON.parse(post.body);
  assert.equal(post.redirect,'error');
  assert.equal(hub?body.associations[0].to.id:body.ParentId,id);
  assert.equal(hub?body.properties.hs_note_body:body.Body,hub?'Demo &lt;a&gt;':input.body);
});

for(const provider of ['google','outlook','salesforce','hubspot']) test(provider+' · errores sin filtrar datos privados',async()=>{
  const env={NEXUS_SALESFORCE_HOST:'demo.my.salesforce.com',['NEXUS_'+provider.toUpperCase()+'_TOKEN']:'private'};
  for(const status of [401,403,429,503]) {
    assert.deepEqual(await query(provider,env,async()=>({ok:false,status,json:async()=>({secret:'private'})})),{error:'HTTP '+status});
  }
  for(const name of ['TimeoutError','AbortError','TypeError']){
    const result=await query(provider,env,async()=>{throw Object.assign(Error('private'),{name})});
    assert.deepEqual(result,{error:name==='TypeError'?'Unavailable':'Timeout'});
  }
});
test('CRM · resultado incierto no reintenta y rotar la cuenta invalida el destino',async()=>{
  const {publishNote}=await import('./integrations.mjs');
  const env={NEXUS_SALESFORCE_HOST:'demo.my.salesforce.com',NEXUS_SALESFORCE_TOKEN:'private'};
  const {rows:[target]}=await query('salesforce',env,async()=>({ok:true,json:async()=>({records:[{Id:'001000000000001',Name:'Demo'}]})}));
  const input={provider:'salesforce',target,approved:true,body:'Texto privado'};
  let count=0;
  const offline=async()=>{count++;throw Error('Texto privado')};
  assert.deepEqual(await publishNote(input,env,offline),{error:'Unknown result'});
  assert.equal(count,1);
  env.NEXUS_SALESFORCE_TOKEN='different';
  assert.deepEqual(await publishNote(input,env,offline),{error:'Account changed'});
  assert.equal(count,1);
});

test('piloto bloquea publicación incluso con aprobación', async () => {
  const {loadSource}=await import('./integrations.mjs');
  for (const provider of ['hubspot','salesforce']) {
    assert.deepEqual(await loadSource({provider,publish:true,approved:true}),{error:'CRM publication disabled'});
  }
});
