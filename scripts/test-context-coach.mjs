// Exercise the packaged server with an empty profile and a loopback-only inference fixture.
import {createServer} from 'node:http';
import {spawn} from 'node:child_process';
import {mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {once} from 'node:events';
import {createInterface} from 'node:readline';
import assert from 'node:assert/strict';

const requests=[];
const mock=createServer(async(req,res)=>{
  res.setHeader('Content-Type','application/json');
  if(req.url==='/api/tags') return res.end(JSON.stringify({models:[{name:'demo:7b'},{model:'demo:7b'},{model:'other:1b'}]}));
  if(req.url!=='/v1/chat/completions') return res.end('{}');
  let raw='';
  for await (const part of req) raw+=part;
  requests.push(JSON.parse(JSON.parse(raw).messages[1].content));
  const seg=requests.at(-1).segments?.[0];
  const content=JSON.stringify(seg?{
    summary:'Planificar piloto',coverage:'Parcial',spokenSummary:'Aclarar plazo',
    objectiveResults:[{objectiveId:'O1',status:'parcial',rationale:'Revisar plazo',uncertainties:[],nextQuestion:'¿Qué fecha?',
      evidence:[{segmentId:seg.id,speaker:seg.speaker,quote:seg.text}]}],strengths:[],improvements:[],unknowns:['¿Qué fecha?'],commitments:[]
  }:{turn:0,note:null,signal:'Plazo',change:'',question:'¿Qué fecha?',opportunity:'Aclarar plazo',coaching:'Escuchar'});
  res.end(JSON.stringify({choices:[{message:{content}}]}));
});
mock.listen(0,'127.0.0.1');
await once(mock,'listening');
const root=mkdtempSync(resolve(tmpdir(),'nexus-coach-'));
const exe=resolve(process.argv[2]??'artifacts/release/Nexus Echo.app/Contents/MacOS/pilot');
const child=spawn(exe,[],{cwd:root,timeout:20000,env:{NEXUS_EXPLICIT_AI:'1',HOME:root,PATH:'/usr/bin:/bin',NEXUS_ECHO_EXTERNAL_NOTICES:'1',
  COPILOT_ROOT:root,COPILOT_DATA_DIR:resolve(root,'data'),COPILOT_SHARED_ROOT:root,COPILOT_BRAIN:'ollama',
  OLLAMA_BASE_URL:'http://127.0.0.1:'+mock.address().port,COPILOT_ANNOUNCE_PORT:'1',COPILOT_SHUTDOWN_STDIN:'1',
  COPILOT_HOST:'127.0.0.1',PORT:'0'}});
const closed=once(child,'close');
child.stderr.pipe(process.stderr);
try {
  let origin;
  for await(const line of createInterface({input:child.stdout})){
    if(line.startsWith('COPILOT_READY ')){origin=line.split(' ')[1];break}
  }
  assert.match(origin,/^http:\/\/localhost:\d+$/);
  const catalog=await fetch(origin+'/settings/catalog?provider=ollama',{headers:{Origin:origin}});
  assert.equal(catalog.status,200);
  assert.deepEqual((await catalog.json()).models,['demo:7b','other:1b']);
  const saved=await fetch(origin+'/settings/models',{method:'POST',headers:{Origin:origin,'Content-Type':'application/json'},
    body:JSON.stringify({changes:{brain:'ollama',ollama:'demo:7b',ollamaDeep:'demo:7b'}})});
  assert.equal(saved.status,200);
  const config=await (await fetch(origin+'/settings/models',{headers:{Origin:origin}})).json();
  assert.equal(config.ollama.saved,'demo:7b');
  assert.equal(config.ollamaDeep.saved,'demo:7b');
  console.log('OK · catálogo local y selección de modelo de análisis y revisión');
  const call=async(path,body,status=200)=>{
    const res=await fetch(origin+'/meeting-review/current'+path,{method:body?'POST':'GET',
      headers:{Origin:origin,'Content-Type':'application/json'},body:JSON.stringify(body)});
    const data=await res.json();
    assert.equal(res.status,status,JSON.stringify(data).slice(0,180));
    return data;
  };
  await call('/agenda',{client:'Demo',objectives:[{id:'O1',text:'Acordar fecha',priority:1}]});
  await call('/transcript-import',{text:'Cliente: Tenemos poco tiempo.'});
  const s=await call('');
  assert.equal(s.providerId,'ollama');
  const {callId,transcriptVersion,agendaVersion}=s;
  const payload={callId,transcriptVersion,agendaVersion,provider:'ollama',count:s.segments.length,
    excerpt:{turns:s.segments,goals:[],notes:[]}};
  await call('/coach',payload,403);
  assert.equal(requests.length,0);
  const card=await call('/coach',{...payload,consent:true});
  assert.equal(card.source.text,s.segments[0].text);
  assert.equal(requests.length,1);
  assert.deepEqual(requests[0].notes,[]);
  assert.deepEqual(Object.keys(requests[0].turns[0]).sort(),['speaker','text']);
  await call('/reviews',{},403);
  assert.equal(requests.length,1);
  const task=await call('/reviews',{callId,provider:'ollama',agendaVersion,transcriptVersion,consent:true},202);
  let review;
  for(let i=0;i<50;i++){
    await new Promise(resolve=>setTimeout(resolve,60));
    review=(await call('')).reviews.find(item=>item.id===task.id);
    if(review?.status==='completed'||review?.status==='failed') break;
  }
  assert.equal(review.status,'completed',JSON.stringify(review.error));
  assert.equal(review.report.objectiveResults[0].evidence[0].quote,s.segments[0].text);
  assert.equal(requests.length,2);
  await call('/transcript-import',{text:'Cliente: nueva intervención.'});
  await call('/coach',{...payload,consent:true},409);
  assert.equal(requests.length,2);
  console.log('OK · pauta, consentimiento, transcripción, cita, informe y rechazo de contexto obsoleto');
} finally {
  child.stdin.end();
  await closed;
  mock.close();
  rmSync(root,{recursive:true,force:true});
}
