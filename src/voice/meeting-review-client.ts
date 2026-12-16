import {spokenReviewIndex} from './meeting-review-policy.js';
import http from 'node:http';
import https from 'node:https';
import { existsSync, readFileSync } from 'node:fs';
/** Jarvis calls the same copilot API; it never creates another evaluation engine. */
export async function requestMeetingReview(base:string, certificate:string):Promise<string>{
  async function request(path:string,method='GET'):Promise<any>{
    const url=new URL(path,base);if(!['localhost','127.0.0.1','[::1]'].includes(url.hostname))throw new Error('El copiloto debe ser local');
    return new Promise((resolve,reject)=>{const transport=url.protocol==='https:'?https:http;const req=transport.request(url,{method,...(url.protocol==='https:'&&existsSync(certificate)?{ca:readFileSync(certificate)}:{})},res=>{let raw='';res.on('data',c=>raw+=c);res.on('end',()=>{try{const d=JSON.parse(raw);if((res.statusCode??500)>=400)reject(new Error(d.error));else resolve(d);}catch{reject(new Error('Respuesta inválida del copiloto'));}});});req.on('error',()=>reject(new Error('Abre el copiloto para revisar la reunión')));req.setTimeout(10000,()=>req.destroy());req.end(method==='POST'?'{}':undefined);});
  }
  const state=await request('/meeting-review/current');
  const prior=state.reviews[spokenReviewIndex(state.reviews.map((r:any)=>r.status),state.reviews.map((r:any)=>Boolean(r.stale)))];
  if(prior)return prior.report.spokenSummary;
  const review=await request('/meeting-review/current/reviews','POST');
  return `Revisión ${review.status}. Se analiza la pauta y la transcripción de la llamada actual con Codex y tu sesión ChatGPT. Abre el panel del copiloto para ver evidencias; cuando termine, pide revisar la pauta otra vez para escuchar el resumen.`;
}
