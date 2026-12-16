/** Reading is user-paced. Backend speed never forces replacement of a visible card. */
export const advicePresentationScript=String.raw`
const readingPanel=document.createElement('div');readingPanel.id='advice-reading-controls';
readingPanel.innerHTML='<p id="advice-queue-status" role="status">El consejo permanecerá hasta que decidas cambiarlo.</p><button id="advice-next" type="button">Ver siguiente consejo</button> <button id="advice-read" type="button">Escuchar este consejo</button><p>La voz automática avisa solo riesgos críticos. Los consejos normales se escuchan con este botón.</p>';
document.getElementById('adviceCard').append(readingPanel);
let readingQueue=[],displayedSupport=null,shownAdvice=false,lastClientVoice=0,clientSpeaking=false,readingEpoch=0,readPending=false;
window.addEventListener('copilot-leave-live',()=>{readingEpoch++;});
const queueLabel=()=>{document.getElementById('advice-queue-status').textContent=readingQueue.length?'Hay un consejo nuevo pendiente. El actual no cambiará hasta que pulses Ver siguiente.':'El consejo permanece visible. Puedes leerlo o escucharlo a tu ritmo.';};
function presentReading(item){displayedSupport=item.support||{focus:item.advice};shownAdvice=true;renderMessage({data:JSON.stringify(item)});queueLabel();}
window.addEventListener('copilot-speaking',event=>{if(event.detail.channel==='cliente'){clientSpeaking=event.detail.speaking;lastClientVoice=Date.now();}});
es.onmessage=ev=>{
  let item;try{item=JSON.parse(ev.data);}catch{return renderMessage(ev);}
  if(item.reset){readingQueue=[];displayedSupport=null;shownAdvice=false;clientSpeaking=false;lastClientVoice=0;readingEpoch++;queueLabel();}
  if(item.state){if(shownAdvice&&displayedSupport)item.support=displayedSupport;else if(item.support){displayedSupport=item.support;shownAdvice=true;}}
  if(item.advice){
    if(item.manual||item.support?.critical){readingQueue=[];presentReading(item);return;}
    readingQueue=[item];queueLabel();
    if(!shownAdvice&&!clientSpeaking&&Date.now()-lastClientVoice>1500){const next=readingQueue.pop();presentReading(next);}return;
  }
  renderMessage({data:JSON.stringify(item)});
};
setInterval(()=>{if(!shownAdvice&&readingQueue.length&&!clientSpeaking&&Date.now()-lastClientVoice>1500){const next=readingQueue.pop();presentReading(next);}},500);
document.getElementById('advice-next').onclick=()=>{if(!readingQueue.length){queueLabel();return;}const next=readingQueue.pop();readingQueue=[];presentReading(next);};
document.getElementById('advice-read').onclick=async()=>{
  if(readPending)return;
  const card=displayedSupport;const text=card&&(card.warning||card.question||card.focus||card.objection);
  if(!text){document.getElementById('advice-queue-status').textContent='Todavía no hay un consejo para escuchar.';return;}
  readPending=true;const epoch=readingEpoch,visibleCard=displayedSupport;const button=document.getElementById('advice-read');button.disabled=true;
  try{const response=await fetch('/speak-advice',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({text})});if(!response.ok)throw Error('No se pudo generar voz; revisa la salida de audio.');const value=await response.json();if(epoch===readingEpoch&&visibleCard===displayedSupport)await playAdvice(value.audio);}
  catch(error){if(epoch===readingEpoch)document.getElementById('advice-queue-status').textContent=error.message;}finally{readPending=false;button.disabled=false;}
};
`;
