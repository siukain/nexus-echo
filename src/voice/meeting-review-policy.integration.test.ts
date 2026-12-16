import {test} from 'node:test';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
const scenario=String.raw`
import http from 'node:http';
import {mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {randomUUID,createHash} from 'node:crypto';
import {MeetingReviewStore} from './src/voice/meeting-review-store.ts';
import {MeetingReviewAPI} from './src/voice/meeting-review-api.ts';
import {requestMeetingReview} from './src/voice/meeting-review-client.ts';
const root=mkdtempSync(join(tmpdir(),'review-policy-http-'));let server;
try{
 const store=new MeetingReviewStore(join(root,'data'),join(root,'Pautas')),id=randomUUID();
 const s=store.load(id);s.agendaVersion=2;s.transcriptVersion=3;
 s.segments=[{id:'segment',speaker:'Cliente',text:'Texto confirmado',origin:'captura'}];
 const fingerprint=createHash('sha256').update(JSON.stringify({agenda:s.agenda,segments:s.segments,coverage:s.coverage})).digest('hex');
 const report=text=>({summary:'',coverage:'',objectiveResults:[],strengths:[],improvements:[],commitments:[],unknowns:[],spokenSummary:text});
 const entry=(id,summary,version)=>({id,fingerprint,status:'completed',agendaVersion:version,transcriptVersion:3,snapshot:{agenda:s.agenda,segments:s.segments,coverage:s.coverage},report:report(summary)});
 s.reviews=[entry('first','resumen anterior',2),entry('second','resumen más reciente',2),entry('stale','no debe leerse',1)];store.save(s);
 let calls=0;const api=new MeetingReviewAPI(store,async()=>{calls++;throw Error('No debe invocar proveedor');},()=>{});
 server=http.createServer(async(req,res)=>{if(!await api.handle(req,res,new URL(req.url,'http://localhost').pathname,id)){res.writeHead(404);res.end();}});
 await new Promise(r=>server.listen(0,'127.0.0.1',r));const base='http://127.0.0.1:'+server.address().port;
 const state=await fetch(base+'/meeting-review/current').then(r=>r.json());
 const cached=await fetch(base+'/meeting-review/current/reviews',{method:'POST',body:'{}'});const selected=await cached.json();
 const spoken=await requestMeetingReview(base,'');
 console.log(JSON.stringify({stale:state.reviews.map(r=>r.stale),cacheId:selected.id,status:cached.status,spoken,calls}));
}finally{if(server)await new Promise(r=>server.close(r));rmSync(root,{recursive:true,force:true});}
`;
test('real local API and review client preserve stale, cache and latest-summary behavior across Rust and original modes',()=>{
 const run=(mode:string)=>{const r=spawnSync(process.execPath,['--import','tsx','--input-type=module','-e',scenario],{cwd:process.cwd(),env:{...process.env,RUST_ANYTHING_MODE:mode,RUST_ANYTHING_UNIT_MEETING_REVIEW_POLICY:''},encoding:'utf8',timeout:20000,windowsHide:true});assert.equal(r.status,0,r.stderr);return JSON.parse(r.stdout);};
 const original=run('old'),native=run('new');assert.deepEqual(native,original);
 assert.deepEqual(native,{stale:[false,false,true],cacheId:'first',status:200,spoken:'resumen más reciente',calls:0});
});
