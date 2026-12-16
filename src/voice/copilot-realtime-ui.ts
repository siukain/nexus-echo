import { wasmWorkspace } from './copilot-navigation.js';

const rustRealtimeBrowserScript = String.raw`
class RealtimeCapture {
  constructor(...args) {
    this.args = args;
    this.cancelled = false;
  }
  get failed() { return this.capture?.failed; }
  async start(stream) {
    const {api} = await window.copilotWasm();
    if (this.cancelled) throw Error('Inicio de transcripción realtime cancelado.');
    this.capture ??= new api.RealtimeCapture(...this.args);
    await this.capture.start(stream);
    return this;
  }
  observe(samples, rate) { this.capture?.observe(samples, rate); }
  async stop() {
    this.cancelled = true;
    await this.capture?.stop();
  }
  async dispose() {
    this.cancelled = true;
    await this.capture?.dispose();
  }
}
`;

export const realtimeBrowserScript = wasmWorkspace ? rustRealtimeBrowserScript : String.raw`
class RealtimeCapture {
  constructor(tag,callId,onPartial,onError){this.tag=tag;this.callId=callId;this.onPartial=onPartial;this.onError=onError;this.turns=[];this.items=new Map();this.finished=new Set();this.writes=Promise.resolve();this.speaking=false;this.bufferStart=Date.now();this.lastVoice=0;this.closed=false;this.stopping=false;}
  async post(action,body){const r=await fetch('/realtime-transcription/'+action,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({callId:this.callId,leaseId:this.leaseId,...body}),signal:AbortSignal.timeout(18000)});const result=await r.json();if(!r.ok)throw Error(result.error||'Realtime no disponible');return result;}
  async start(stream){try{const token=await this.post('secret',{channel:this.tag});this.leaseId=token.leaseId;this.peer=new RTCPeerConnection();this.dc=this.peer.createDataChannel('oai-events');this.dc.onmessage=e=>{try{this.event(JSON.parse(e.data));}catch(error){this.fail(error);}};this.dc.onclose=()=>{if(!this.stopping)this.fail(Error('Canal realtime cerrado'));};this.peer.onconnectionstatechange=()=>{if(!this.stopping&&['failed','disconnected'].includes(this.peer.connectionState))this.fail(Error('Conexión realtime perdida'));};for(const track of stream.getAudioTracks())this.peer.addTrack(track,stream);
  await this.peer.setLocalDescription(await this.peer.createOffer());if(this.peer.iceGatheringState!=='complete')await new Promise((resolve,reject)=>{const timer=setTimeout(()=>reject(Error('ICE realtime agotado')),10000);this.peer.addEventListener('icegatheringstatechange',()=>{if(this.peer.iceGatheringState==='complete'){clearTimeout(timer);resolve();}});});
  const response=await fetch('https://api.openai.com/v1/realtime/calls',{method:'POST',headers:{Authorization:'Bearer '+token.value,'Content-Type':'application/sdp'},body:this.peer.localDescription.sdp,signal:AbortSignal.timeout(20000)});if(!response.ok)throw Error('OpenAI rechazó WebRTC realtime ('+response.status+'). Elige Whisper local si necesitas continuar.');await this.peer.setRemoteDescription({type:'answer',sdp:await response.text()});await new Promise((resolve,reject)=>{if(this.dc.readyState==='open')return resolve();const timer=setTimeout(()=>reject(Error('Realtime no abrió canal')),10000);this.dc.onopen=()=>{clearTimeout(timer);resolve();};});this.bufferStart=Date.now();this.ttl=setTimeout(()=>this.fail(Error('Sesión realtime llegó al límite55min; pausa y reconecta.')),token.maxDurationMs);return this;
  }catch(error){await this.dispose();throw error;}}
  fail(error){if(this.failed)return;this.failed=error;this.onError(error);void this.dispose();}
  observe(samples,rate){if(this.stopping||this.failed||this.dc?.readyState!=='open')return;const now=Date.now();let power=0;for(const x of samples)power+=x*x;const voice=Math.sqrt(power/samples.length)>0.008;if(voice){if(!this.speaking)this.speechStart=now-samples.length/rate*1000;this.speaking=true;this.lastVoice=now;}
    const active=now-this.lastVoice<800;if(active!==this.reportedSpeech){this.reportedSpeech=active;if(typeof window!=='undefined'&&window.dispatchEvent)window.dispatchEvent(new CustomEvent('copilot-speaking',{detail:{channel:this.tag,speaking:active}}));}
    if(this.speaking&&now-this.bufferStart>=120&&(now-this.lastVoice>=300||now-this.bufferStart>=8000))this.commit(now);
    else if(!this.speaking&&now-this.bufferStart>=2000){this.dc.send(JSON.stringify({type:'input_audio_buffer.clear'}));this.bufferStart=now;}
  }
  commit(now){if(this.dc?.readyState!=='open'||!this.speaking||now-this.bufferStart<120)return;this.turns.push({captureStart:this.speechStart||this.bufferStart,captureEnd:now,itemId:null,text:null});this.dc.send(JSON.stringify({type:'input_audio_buffer.commit'}));this.speaking=false;this.bufferStart=now;}
  event(e){if(e.type==='error'||e.type==='conversation.item.input_audio_transcription.failed'){this.fail(Error('Error de transcripción API: '+(e.error?.code||e.type)));return;}
    if(e.type==='input_audio_buffer.committed'){const turn=this.turns.find(t=>!t.itemId);if(!turn){this.fail(Error('Commit sin turno local; no se persistió texto incierto'));return;}turn.itemId=e.item_id;const item=this.items.get(e.item_id);if(item?.final!==undefined)turn.text=item.final;this.drain();}
    if(e.type==='conversation.item.input_audio_transcription.delta'){if(this.finished.has(e.item_id))return;const item=this.items.get(e.item_id)||{partial:''};item.partial+=e.delta||'';this.items.set(e.item_id,item);this.onPartial(item.partial);}
    if(e.type==='conversation.item.input_audio_transcription.completed'){if(this.finished.has(e.item_id))return;const item=this.items.get(e.item_id)||{partial:''};item.final=e.transcript||'';item.available=Date.now();this.items.set(e.item_id,item);const turn=this.turns.find(t=>t.itemId===e.item_id);if(turn)turn.text=item.final;this.drain();}}
  drain(){while(this.turns.length&&this.turns[0].itemId&&this.turns[0].text!==null){const turn=this.turns.shift();if(this.finished.has(turn.itemId))continue;this.finished.add(turn.itemId);const transcriptAvailable=this.items.get(turn.itemId)?.available||Date.now();this.writes=this.writes.then(()=>this.post('final',{itemId:turn.itemId,text:turn.text,captureStart:turn.captureStart,captureEnd:turn.captureEnd,transcriptAvailable})).catch(error=>{this.fail(error);throw error;});this.writes.catch(()=>{});this.onPartial('');}}
  async stop(){if(this.closed){if(this.failed)throw this.failed;return;}this.stopping=true;clearTimeout(this.ttl);this.commit(Date.now());try{const until=Date.now()+10000;while(this.turns.length&&Date.now()<until&&!this.failed)await new Promise(r=>setTimeout(r,40));if(this.turns.length)throw Error('Faltan finales realtime; respaldo de audio conservado.');await this.writes;if(this.failed)throw this.failed;}finally{await this.dispose();}}
  async dispose(){clearTimeout(this.ttl);this.closed=true;this.stopping=true;this.dc?.close();this.peer?.close();if(this.leaseId){await this.post('release',{}).catch(()=>{});this.leaseId=null;}}
}
`;
