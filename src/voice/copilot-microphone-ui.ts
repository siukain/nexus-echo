export const microphoneScript=String.raw`
let selectedMic='';try{selectedMic=localStorage.getItem('copilot_microphone')||'';}catch{}
let previewStream=null,previewContext=null,previewTimer=null,previewVersion=0;
const micSelect=$('cw-mic-select'),micStatus=$('cw-mic-status'),micLevel=$('cw-mic-level');
const micConstraints=()=>({echoCancellation:false,autoGainControl:false,noiseSuppression:false,...(selectedMic?{deviceId:{exact:selectedMic}}:{})});
function stopMicPreview(){previewVersion++;$('cw-mic-test').disabled=false;clearInterval(previewTimer);previewStream?.getTracks().forEach(t=>t.stop());previewStream=null;previewContext?.close();previewContext=null;micLevel.value=0;}
async function listMicrophones(){if(!navigator.mediaDevices?.enumerateDevices)return;const devices=(await navigator.mediaDevices.enumerateDevices()).filter(d=>d.kind==='audioinput');micSelect.replaceChildren();const fallback=document.createElement('option');fallback.value='';fallback.textContent='Predeterminado del sistema';micSelect.append(fallback);for(const d of devices){const option=document.createElement('option');option.value=d.deviceId;option.textContent=d.label||'Micrófono (autoriza acceso para ver nombre)';micSelect.append(option);}if(selectedMic&&!devices.some(d=>d.deviceId===selectedMic)){const missing=document.createElement('option');missing.value=selectedMic;missing.textContent='Micrófono guardado no disponible';micSelect.append(missing);micStatus.textContent='El micrófono elegido no está disponible. Conéctalo o elige otro.';}micSelect.value=selectedMic;}
async function testMicrophone(){
 if(window.copilotCapture?.status().microphone)throw Error('Pausa la reunión antes de probar o cambiar el micrófono.');
 stopMicPreview();const version=previewVersion;$('cw-mic-test').disabled=true;
 try{
  const stream=await navigator.mediaDevices.getUserMedia({audio:micConstraints()});
  if(version!==previewVersion){stream.getTracks().forEach(t=>t.stop());return;}
  previewStream=stream;const track=stream.getAudioTracks()[0];
  micStatus.textContent='Probando: '+(track.label||'Micrófono seleccionado')+'. Habla: la barra debe moverse. Prueba local de 8 segundos; no se envía audio.';
  await listMicrophones();if(version!==previewVersion)return;
  const context=new AudioContext();previewContext=context;await context.resume();if(version!==previewVersion)return;
  const analyser=context.createAnalyser();analyser.fftSize=256;context.createMediaStreamSource(stream).connect(analyser);
  const samples=new Float32Array(analyser.fftSize);let detected=false;const until=Date.now()+8000;
  previewTimer=setInterval(()=>{if(version!==previewVersion)return;analyser.getFloatTimeDomainData(samples);const rms=Math.sqrt(samples.reduce((sum,x)=>sum+x*x,0)/samples.length);micLevel.value=Math.min(100,Math.round(rms*500));if(rms>0.008)detected=true;if(Date.now()>=until){stopMicPreview();micStatus.textContent=detected?'Se detectó audio en '+(track.label||'el micrófono elegido')+'.':'No se detectó señal. Revisa mute, conexión o elige otro micrófono.';}},100);
 }catch(error){if(version!==previewVersion)return;stopMicPreview();throw error;}
}

window.copilotMicrophone={constraints:micConstraints,stopPreview:stopMicPreview,refresh:listMicrophones,test:testMicrophone,active:track=>{micStatus.textContent='En uso: '+(track.label||'Micrófono seleccionado');$('cw-mic-ready').textContent='Micrófono · '+(track.label||'conectado');$('cw-active-mic').textContent='Micrófono: '+(track.label||'seleccionado');micSelect.disabled=true;},idle:()=>{micSelect.disabled=false;$('cw-active-mic').textContent='Micrófono · captura detenida';},};
micSelect.onchange=()=>{if(window.copilotCapture?.status().microphone)return;stopMicPreview();selectedMic=micSelect.value;try{localStorage.setItem('copilot_microphone',selectedMic);}catch{}micStatus.textContent='Elección guardada. Pulsa Probar micrófono para comprobarla.';};
$('cw-mic-test').onclick=()=>testMicrophone().catch(e=>{micStatus.textContent=e.message;});
$('cw-mic-refresh').onclick=()=>listMicrophones().catch(e=>{micStatus.textContent=e.message;});
if(typeof navigator!=='undefined'){listMicrophones().catch(e=>{micStatus.textContent=e.message;});navigator.mediaDevices?.addEventListener?.('devicechange',()=>listMicrophones().catch(()=>{}));}
window.addEventListener('pagehide',stopMicPreview);
`;
