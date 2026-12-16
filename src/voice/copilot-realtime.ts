import {finalTranscriptValid,makeTranscriptionSession} from './copilot-transport-policy.js';
import type { IncomingMessage,ServerResponse } from 'node:http';
import { randomUUID,createHash } from 'node:crypto';
import { liveRequestAllowed } from './copilot-live.js';
export const transcriptionSession=makeTranscriptionSession();
type Final={callId:string;channel:'yo'|'cliente';itemId:string;text:string;captureStart:number;captureEnd:number;transcriptAvailable:number};
export class RealtimeTranscriptionAPI {
  private leases=new Map<string,{callId:string;channel:'yo'|'cliente';expires:number}>();
  private creating=new Set<string>();
  private issued:number[]=[];
  get active():boolean{return this.creating.size>0||[...this.leases.values()].some(lease=>lease.callId===this.current()&&lease.expires>Date.now());}
  constructor(readonly current:()=>string,readonly accept:(value:Final)=>void,readonly request:typeof fetch=fetch,readonly key:()=>string|undefined=()=>process.env.OPENAI_API_KEY){}
  async handle(req:IncomingMessage,res:ServerResponse,path:string,origin:string):Promise<boolean>{
    if(!path.startsWith('/realtime-transcription'))return false;
    res.setHeader('Cache-Control','no-store');const send=(code:number,value:unknown)=>{res.writeHead(code,{'Content-Type':'application/json'});res.end(JSON.stringify(value));};
    if(req.method!=='POST'||!liveRequestAllowed(req,origin)){send(403,{error:'Solo localhost y mismo origen.'});return true;}
    let lock='';
    try{
      let raw='';for await(const chunk of req){raw+=chunk;if(Buffer.byteLength(raw)>25000)throw Error('Entrada excesiva');}const b=JSON.parse(raw);
      if(b.callId!==this.current()){send(409,{error:'La llamada cambió'});return true;}
      for(const [id,lease]of this.leases)if(lease.expires<Date.now()||lease.callId!==b.callId)this.leases.delete(id);
      if(path.endsWith('/secret')){
        if(!['yo','cliente'].includes(b.channel))throw Error('Canal inválido');lock=b.callId+':'+b.channel;
        if(this.creating.has(lock)||[...this.leases.values()].some(l=>l.channel===b.channel)){send(429,{error:'Canal ya conectado; pausa antes de reconectar.'});return true;}
        this.issued=this.issued.filter(ts=>Date.now()-ts<60000);
        if(this.issued.length>=4){send(429,{error:'Máximo cuatro conexiones nuevas por minuto; revisa la conexión antes de reintentar.'});return true;}
        this.creating.add(lock);const key=this.key();if(!key){send(503,{error:'Falta API key; elige Whisper local explícitamente.'});return true;}
        this.issued.push(Date.now());
        const upstream=await this.request('https://api.openai.com/v1/realtime/client_secrets',{method:'POST',headers:{Authorization:'Bearer '+key,'Content-Type':'application/json','OpenAI-Safety-Identifier':createHash('sha256').update('copilot-local').digest('hex')},body:JSON.stringify({expires_after:{anchor:'created_at',seconds:60},session:{...transcriptionSession,audio:{input:{...transcriptionSession.audio.input,transcription:{...transcriptionSession.audio.input.transcription,model:process.env.COPILOT_REALTIME_MODEL || transcriptionSession.audio.input.transcription.model}}}}}),signal:AbortSignal.timeout(15000)});
        if(!upstream.ok){send(502,{error:'Transcripción API no disponible; no se activó Whisper automáticamente.',upstreamStatus:upstream.status});return true;}
        const result=await upstream.json() as {value?:string;expires_at?:number};if(typeof result.value!=='string'||typeof result.expires_at!=='number'||result.expires_at<=Date.now()/1000)throw Error('Token inválido');
        if(b.callId!==this.current()){send(409,{error:'La llamada cambió durante la conexión'});return true;}
        const leaseId=randomUUID();this.leases.set(leaseId,{callId:b.callId,channel:b.channel,expires:Date.now()+55*60000});send(201,{value:result.value,expires_at:result.expires_at,leaseId,maxDurationMs:55*60000});return true;
      }
      const lease=this.leases.get(b.leaseId);if(!lease)throw Error('Sesión expirada o desconocida');
      if(path.endsWith('/release')){this.leases.delete(b.leaseId);send(200,{ok:true});return true;}
      if(!finalTranscriptValid(path,b.itemId,b.text,b.captureStart,b.captureEnd,b.transcriptAvailable))throw Error('Transcripción final inválida');
      this.accept({callId:lease.callId,channel:lease.channel,itemId:b.leaseId+':'+b.itemId,text:b.text,captureStart:b.captureStart,captureEnd:b.captureEnd,transcriptAvailable:b.transcriptAvailable});send(200,{ok:true});
    }catch{send(400,{error:'No se pudo completar transcripción realtime; audio conservado, sin fallback automático.'});}finally{if(lock)this.creating.delete(lock);}return true;
  }
}
