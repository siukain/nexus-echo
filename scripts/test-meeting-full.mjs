// Windows only. The reserved title selects benchmark_audio, never WASAPI.
import assert from 'node:assert/strict';
import {execFileSync,spawn} from 'node:child_process';
import {createHash,randomUUID} from 'node:crypto';
import {existsSync,mkdtempSync,readFileSync,renameSync,writeFileSync} from 'node:fs';
import {createInterface} from 'node:readline';
import {join,resolve} from 'node:path';
import {cpus,homedir,release,tmpdir} from 'node:os';
import {setTimeout as delay} from 'node:timers/promises';
import {ClientMemory} from '../tmp/nexus-echo/client_memory.mjs';
import {verifyMeetingMedia} from './verify-meeting-media.mjs';

assert.equal(process.platform,'win32');
const smoke=process.argv.includes('--smoke');
const [first,second]=smoke?[48,12]:[120,480];
const cargo=process.env.CARGO || join(homedir(),'.cargo','bin','cargo.exe');
const uiManifest='tmp/nexus-echo/Cargo.toml';
const run=(exe,args,opts={})=>execFileSync(exe,args,{windowsHide:true,encoding:'utf8',maxBuffer:32*1024*1024,...opts});
function binary(manifest,name,tests=true) {
  const args=tests?['test','--no-run']:['build','--release'];
  const log=run(cargo,[...args,'--locked','--offline','--manifest-path',manifest,'--bin',name,'--message-format=json']);
  const artifact=log.trim().split(/\r?\n/).map(JSON.parse).find(r=>r.target?.name===name&&r.executable&&r.profile.test===tests);
  assert(artifact,'Missing binary '+name);
  return artifact.executable;
}
const server=binary('rust/app/Cargo.toml','pilot');
const ui=binary(uiManifest,'nexus-echo');
const worker=binary(uiManifest,'capture-worker',false);
const root=mkdtempSync(join(tmpdir(),'nexus-meeting-'));
console.log(root);
const path=name=>join(root,name);
const read=name=>JSON.parse(readFileSync(path(name),'utf8'));
function signal(name,data=true){
  writeFileSync(path(name+'.tmp'),JSON.stringify(data));
  renameSync(path(name+'.tmp'),path(name));
}
const title='MC-Synthetic-'+randomUUID().replaceAll('-','');
const env={...process.env,NEXUS_MEETING_TEST:root,MC_EXPERIMENTAL_ENCODER:'pipe',MC_SYNC_MARKERS:'0'};
const children=new Set();
let failure;
function start(exe,args,seconds,interactive=false){
  const child=spawn(exe,args,{windowsHide:exe!=='powershell.exe',env,stdio:[interactive?'pipe':'ignore','pipe','pipe']});
  children.add(child);
  let log='';
  for(const stream of [child.stdout,child.stderr])stream.on('data',b=>{log=(log+b).slice(-3500)});
  child.on('error',e=>{failure=e});
  const timer=setTimeout(()=>child.kill(),seconds*1000);
  const done=new Promise(resolve=>child.once('close',code=>{
    clearTimeout(timer);
    if(code!==0 && children.has(child))console.error(log.slice(-800));
    if(children.delete(child)&&code!==0) failure??=new Error(exe+' closed '+code+'\n'+log);
    resolve();
  }));
  return {child,done,output:()=>log};
}
function check(){ if(failure) throw failure; }
async function wait(condition,seconds=20){
  const end=Date.now()+seconds*1000;
  while(!condition()){
    check();
    assert(Date.now()<end,'Timeout: '+condition);
    await delay(50);
  }
}
const db=path('clients.sqlite');
const cli=payload=>JSON.parse(run(process.execPath,['tmp/nexus-echo/client_memory_cli.mjs'],{input:JSON.stringify({db,...payload})}));
const manifest=()=>read('capture/manifest.json').segments;
async function capture(resuming,seconds) {
  const before=resuming?first/2:0;
  const proc=start(worker,[resuming?'--durable-resume-probe':'--durable-cpu-probe',title,path('capture'),String(seconds)],seconds+100);
  await wait(()=>existsSync(path('capture/anchor-'+String(before).padStart(8,'0')+'.json')),75);
  signal(resuming?'resume':'live');
  if(resuming){
    await wait(()=>existsSync(path('marker.json')));
    cli({action:'bookmarkSet',callId:read('ready.json').callId,id:read('marker.json').id});
  }
  await proc.done; check();
  writeFileSync(path(resuming?"resume.log":"capture.log"),proc.output());
  assert.equal(manifest().length,before+seconds/2);
  console.log('Captured',seconds,'seconds, committed',manifest().length,'segments');
}
const started=Date.now();
try {
  const backend=start(server,['meeting_full_synthetic','--ignored','--nocapture'],800);
  await wait(()=>existsSync(path('ready.json')));
  const {callId}=read('ready.json');
  const memory=new ClientMemory(db);
  try{
    for(const id of ['A','B']) memory.client(id,'Ejemplo');
    memory.session(callId,path('capture/manifest.json'));
    assert.deepEqual(memory.prepare(callId,'A'),[]);
  }finally{memory.close()}
  const fixture=start('powershell.exe',['-NoProfile','-STA','-File',resolve('scripts/benchmark-source.ps1'),title,smoke?'10':'32'],760);
  await wait(()=>fixture.output().includes('READY'));
  await delay(800);
  await capture(false,first);
  signal('pause');
  await wait(()=>existsSync(path('paused')));
  const paused=manifest();
  await delay(3200);
  assert.deepEqual(manifest(),paused);
  await capture(true,second);
  signal('finish',(first+second)*1000);
  await backend.done;check();
  if (children.delete(fixture.child)) fixture.child.kill();
  assert(existsSync(path('review.json')),backend.output());
  const report=read('review.json');
  assert.equal(report.callId,callId);
  assert.equal(report.agenda.objectives.length,5);
  assert.equal(report.workflow.progress.Plazo,'partial');
  assert.equal(Object.values(report.workflow.progress).filter(x=>x==='done').length,3);
  const net=read('network.json');
  assert(net.restored-net.lost>=30000);
  const anchors=manifest().map((s,i)=>{
    assert.equal(s.sequence,i);assert.equal(s.start_ms,i*2000);assert.equal(s.end_ms,i*2000+2000);
    return read('capture/anchor-'+String(i).padStart(8,'0')+'.json');
  });
  const during=anchors.filter(a=>a.start_epoch_ms>=net.lost&&a.end_epoch_ms<=net.restored);
  assert(during.length>=13,'Recording stalled during outage');
  const pauseMs=anchors[first/2].start_epoch_ms-anchors[first/2-1].end_epoch_ms;
  assert(pauseMs>=3000);
  const destination=path('meeting.mp4');
  for(const command of ['recover','export']){
    const input=JSON.stringify({version:1,command,recording_id:callId,request_id:command,directory:path('capture'),destination})+'\n';
    // EOF means cancellation to the worker. Keep the control pipe open through its reply.
    const proc=start(worker,[],480,true);
    const lines=createInterface({input:proc.child.stdout});
    proc.child.stdin.write(input);
    const reply=await lines[Symbol.asyncIterator]().next();
    proc.child.stdin.end();
    await proc.done;check();
    assert(!reply.done,proc.output());
    const response=JSON.parse(reply.value);
    assert.equal(response.recording_id,callId);
    assert.equal(response.request_id,command);
    assert.equal(response.event,command==='recover'?'recovered':'exported',JSON.stringify(response));
  }
  const duration=Number(run('ffprobe',['-v','error','-show_entries','format=duration','-of','csv=p=0',destination]));
  assert(Math.abs(duration-first-second)<0.15);
  run('ffmpeg',['-v','error','-xerror','-i',destination,'-f','null','-']);
  const bookmark=cli({action:'bookmarkGet',callId});
  signal('bookmark.json',bookmark);
  run(ui,['meeting_full_marker','--ignored','--nocapture'],{env,timeout:30000});
  const seek=read('seek.json');
  assert(seek.mediaMs>=first*1000);
  const anchor=anchors[Math.floor(seek.mediaMs/2000)];
  assert(Math.abs(anchor.start_epoch_ms+seek.offsetMs-read('marker.json').ts)<=500);
  const media=verifyMeetingMedia(root);
  const [commitment]=report.reviews[0].report.commitments;
  assert.equal(report.reviews[0].report.commitments.length,1);
  const evidence=commitment.evidence[0];
  assert.equal(evidence.segmentId,bookmark.segment_id);
  assert.equal(evidence.quote,'Confirmo que entregaré el informe el 15 de diciembre.');
  assert.equal(commitment.owner,null);
  // Explicit synthetic user validation, separate from the model's proposal.
  cli({action:'save',callId,evidence:evidence.segmentId,text:evidence.quote});
  const next=new ClientMemory(db);
  try{
    const facts=next.prepare('second-A','A');
    assert.equal(facts.length,1);
    assert.equal(facts[0].evidence,bookmark.segment_id);
    assert.equal(facts[0].text,evidence.quote);
    assert.deepEqual(next.prepare('second-B','B'),[]);
  }finally{next.close()}
  const summary={revision:run('git',['rev-parse','HEAD']).trim(),windows:release(),cpu:cpus()[0].model,node:process.version,
    worker:createHash('sha256').update(readFileSync(worker)).digest('hex'),smoke,duration,elapsedMs:Date.now()-started,
    objectives:report.workflow.progress,segments:anchors.length,turns:report.segments.length,pauseMs,
    outageMs:net.restored-net.lost,segmentsDuringOutage:during.length,marker:seek,media,clientIsolation:true};
  signal('summary.json',summary);
  console.log(summary);
}finally{
  for(const child of children){children.delete(child);child.kill()}
}
