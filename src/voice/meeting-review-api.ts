import {reviewIsStale,cachedReviewIndex} from './meeting-review-policy.js';
import type { IncomingMessage, ServerResponse } from 'node:http';
import { createHash, randomUUID } from 'node:crypto';
import { MeetingReviewStore } from './meeting-review-store.js';
import { evaluateMeeting, publicReviewError, type Evaluator } from './meeting-review.js';
export class MeetingReviewAPI {
  private controllers=new Map<string,AbortController>();
  constructor(readonly store:MeetingReviewStore,readonly evaluator:Evaluator,readonly emit:(event:unknown)=>void, readonly deleteCall?:(id:string,clearClient?:string)=>unknown, readonly agendaChanged?:(id:string)=>void, readonly provider:()=>string=()=> 'Codex / sesión ChatGPT; consume límites; sin fallback'){store.recoverInterrupted();}
  get isRunning(){return this.controllers.size>0;}
  cancel(callId:string){this.controllers.get(callId)?.abort();}
  async handle(req:IncomingMessage,res:ServerResponse,path:string,currentId:string):Promise<boolean>{
    if(!path.startsWith('/meeting-review'))return false;
    const send=(code:number,data:unknown)=>{res.writeHead(code,{'Content-Type':'application/json'});res.end(JSON.stringify(data));};
    try {
      const parts=path.split('/').filter(Boolean); const id=parts[1]==='current'?currentId:parts[1]; const action=parts[2];
      if(path==='/meeting-review/history'){send(200,this.store.history());return true;}
      if(path==='/meeting-review/catalog'){send(200,this.store.catalog());return true;}
      if(!id)throw new Error('Llamada requerida');
      if(req.method==='GET'){const s=this.store.load(id);send(200,{...s,reviews:s.reviews.map(r=>({...r,stale:reviewIsStale(s.agendaVersion,s.transcriptVersion,r.agendaVersion,r.transcriptVersion)})),provider:this.provider()});return true;}
      let raw='';for await(const chunk of req){raw+=chunk;if(raw.length>2_100_000)throw new Error('Entrada demasiado grande');} const body=raw?JSON.parse(raw):{};
      if(!['POST','PUT','DELETE'].includes(req.method??''))throw new Error('Método no permitido');
      if(req.method==='DELETE'){this.cancel(id);const detail=this.deleteCall?.(id,typeof body.clearClientMemory==='string'?body.clearClientMemory:undefined);this.store.delete(id);send(200,{deleted:true,detail:detail??'Fuentes de revisión eliminadas; integración de llamada no configurada.'});return true;}
      if(action==='workflow'){send(200,this.store.workflow(id,body));return true;}
      if(action==='agenda'){const state=this.store.saveAgenda(id,body);if(id===currentId)this.agendaChanged?.(id);send(200,state);return true;}
      if(action==='select'){const state=this.store.agenda(id,this.store.readAgenda(body.name,String(body.client??'')),body.name);if(id===currentId)this.agendaChanged?.(id);send(200,state);return true;}
      if(action==='auto'){const result=this.store.auto(id,String(body.client??''));if(result.loaded&&id===currentId)this.agendaChanged?.(id);send(200,result);return true;}
      if(action==='transcript-import'){send(200,this.store.import(id,body.text,String(body.coverage??'Importación; cobertura no confirmada.')));return true;}
      if(action==='cancel'){this.cancel(id);send(200,{cancelled:true});return true;}
      if(action!=='reviews')throw new Error('Acción desconocida');
      const s=this.store.load(id);if(!s.segments.length)throw new Error('Transcripción vacía');
      const fingerprint=createHash('sha256').update(JSON.stringify({agenda:s.agenda,segments:s.segments,coverage:s.coverage})).digest('hex');
      const existing=s.reviews[cachedReviewIndex(s.reviews.map(r=>r.fingerprint),s.reviews.map(r=>r.status),fingerprint)];if(existing){send(200,existing);return true;}
      if(this.controllers.has(id))throw new Error('Revisión en curso');
      const review={id:randomUUID(),fingerprint,status:'running' as const,provider:this.provider(),agendaVersion:s.agendaVersion,transcriptVersion:s.transcriptVersion,snapshot:{agenda:s.agenda,segments:s.segments,coverage:s.coverage}};s.reviews.push(review);this.store.save(s);
      const controller=new AbortController();this.controllers.set(id,controller);this.emit({reviewStarted:{callId:id,reviewId:review.id}});send(202,review);
      void evaluateMeeting(s.agenda,s.segments,s.coverage,this.evaluator,controller.signal).then(report=>{
        const latest=this.store.load(id);const item=latest.reviews.find(r=>r.id===review.id);if(!item)return;
        if(controller.signal.aborted){item.status='cancelled';}else{item.status='completed';item.report=report;}this.store.save(latest);this.emit({reviewCompleted:{callId:id,reviewId:review.id}});
      }).catch(error=>{const latest=this.store.load(id);const item=latest.reviews.find(r=>r.id===review.id);if(item){item.status=controller.signal.aborted?'cancelled':'failed';item.error=controller.signal.aborted?'Revisión cancelada. Puedes iniciarla de nuevo.':publicReviewError(error);this.store.save(latest);this.emit({reviewFailed:{callId:id,reviewId:review.id}});}}).finally(()=>this.controllers.delete(id));
      return true;
    }catch(error){send(400,{error:error instanceof Error?error.message:'Entrada inválida'});return true;}
  }
}
