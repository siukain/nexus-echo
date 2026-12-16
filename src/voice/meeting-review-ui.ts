export const meetingReviewUI = `<style>
#meeting-review-panel { min-width:0;max-width:100%;box-sizing:border-box;overflow-wrap:anywhere; }
#meeting-review-panel input,#meeting-review-panel select,#meeting-review-panel textarea {box-sizing:border-box;max-width:100%;background:#151e2d;color:#e9eef5;border:1px solid #657080;padding:8px;}
#meeting-review-panel button{max-width:100%;white-space:normal;margin:4px;}
@media(max-width:700px){.mainCol{min-width:0!important;width:100%!important;max-width:100%!important;}canvas,.voiceViz{max-width:100%!important;}.controlRow{flex-wrap:wrap!important;}#meeting-review-panel input,#meeting-review-panel select{width:100%;} }
</style><section id="meeting-review-panel" style="padding:16px;border:1px solid #657080;margin:16px;border-radius:12px">
<h2>Revisión de reunión contra pauta</h2>
<p>Se utiliza el proveedor seleccionado en Ajustes: suscripción ChatGPT o API con facturación por tokens. Se procesan pauta y transcripción completas; sin cambio automático de proveedor. Confirma permisos de uso de datos antes de revisar.</p>
<label>Cliente <input id="mr-client" placeholder="DemoCliente"></label> <button id="mr-auto">Buscar pauta automáticamente</button>
<label id="mr-import-agenda">Importar pauta JSON <input type="file" id="mr-agenda-file" accept=".json,application/json"></label>
<select id="mr-catalog" aria-label="Pautas guardadas"></select><button id="mr-select">Cargar pauta</button>
<p id="mr-status" role="status"></p>
<label>Propósito <select id="mr-purpose"><option value="descubrimiento">Descubrimiento</option><option value="propuesta">Propuesta</option><option value="negociacion">Negociación</option><option value="seguimiento">Seguimiento</option><option value="practica">Práctica</option><option value="tecnica">Técnica</option></select></label>
<label>Objetivos (uno por línea)<textarea id="mr-objectives" style="width:100%;min-height:140px"></textarea></label>
<label>Contexto y resultado esperado<textarea id="mr-context" style="width:100%;min-height:100px"></textarea></label>
<button id="mr-save">Confirmar y guardar versión de pauta</button>
<label>Transcripción importada (una intervención por línea; Nombre: texto)<textarea id="mr-transcript" style="width:100%;min-height:120px"></textarea></label>
<label>Cobertura <input id="mr-coverage" value="Importación; confirmar si es completa y atribuciones de hablantes."></label>
<button id="mr-import">Importar / reemplazar transcripción</button><button id="mr-review">Revisar reunión</button><button id="mr-cancel">Cancelar revisión</button>
<button id="mr-refresh">Actualizar informe</button><button id="mr-export">Exportar informe JSON</button><button id="mr-speak">Leer resumen (voz del navegador)</button>
<div id="mr-report"></div><details><summary>Fuentes de evidencia</summary><div id="mr-sources"></div></details>
</section>
<script>
(()=>{let state=null;let dirty=false;let selectedCall="current"; const el=id=>document.getElementById('mr-'+id);const status=t=>el('status').textContent=t;
async function api(action,body){const r=await fetch('/meeting-review/'+selectedCall+(action?'/'+action:''),body?{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)}:{});const d=await r.json();if(!r.ok)throw Error(d.error);return d;}
function node(tag,text,parent){const n=document.createElement(tag);n.textContent=text;parent.append(n);return n;}
function render(){const root=el('report');root.replaceChildren();const sources=el('sources');sources.replaceChildren();const allSources=new Map(state.segments.map(s=>[s.id,s]));for(const r of state.reviews)for(const s of r.snapshot.segments)allSources.set(s.id,s);for(const s of allSources.values()){const n=node('p',s.speaker+': '+s.text,sources);n.id='mr-segment-'+s.id;}
for(const review of state.reviews.slice().reverse()){node('h3','Revisión '+review.status+(review.stale?' · DESACTUALIZADA':''),root);if(review.provider)node('p','Proveedor de esta revisión: '+review.provider,root);if(review.error)node('p',review.error,root);if(!review.report)continue;const report=review.report;node('p',report.summary,root);node('p','Cobertura: '+report.coverage,root);const table=document.createElement('table');table.style.width='100%';table.style.borderCollapse='collapse';const header=node('tr','',table);for(const t of ['Objetivo','Estado','Fundamento'])node('th',t,header);for(const o of report.objectiveResults){const row=node('tr','',table);node('td',review.snapshot.agenda?.objectives.find(x=>x.id===o.objectiveId)?.text||o.objectiveId,row);node('td',o.status.replaceAll('_',' '),row);node('td',o.rationale,row);}root.append(table);
const evidence=items=>{for(const e of items){const a=node('a',e.speaker+': “'+e.quote+'”',root);a.href='#mr-segment-'+e.segmentId;node('br','',root);}};
for(const o of report.objectiveResults){node('h4',(review.snapshot.agenda?.objectives.find(x=>x.id===o.objectiveId)?.text||o.objectiveId)+' · '+o.status,root);node('p',o.rationale,root);evidence(o.evidence);node('p','Incertidumbres: '+o.uncertainties.join('; ')+' Próxima pregunta: '+o.nextQuestion,root);}
for(const s of report.strengths){node('p','Fortaleza: '+s.observation,root);evidence(s.evidence);}for(const i of report.improvements){node('p','Mejora '+i.priority+': '+i.observation,root);evidence(i.evidence);node('p','Frase alternativa: '+i.alternative,root);}for(const c of report.commitments){node('p','Compromiso: '+c.action+' · '+(c.owner||'responsable pendiente')+' · '+(c.date||'fecha pendiente'),root);evidence(c.evidence);}node('p','Pendientes: '+report.unknowns.join('; '),root);}}
async function refresh(){state=await api();const a=state.agenda;if(!dirty){el('client').value=a?.client||el('client').value;el('purpose').value=a?.purpose||'descubrimiento';el('context').value=a?.context||'';el('objectives').value=a?.objectives.map(o=>o.text).join('\\n')||'';}render();window.dispatchEvent(new CustomEvent('review-state',{detail:state}));status(state.provider+' · '+state.segments.length+' segmentos'+(state.agenda&&!state.agenda.objectives.length?' · Pauta sin objetivos: completa y confirma objetivos para medir cumplimiento.':''));}
async function refreshCatalog(){
  const response=await fetch('/meeting-review/catalog',{cache:'no-store'});
  if(!response.ok)throw Error('No se pudo cargar la biblioteca de pautas.');
  const list=await response.json();
  const catalog=el('catalog'), previous=catalog.value;
  catalog.replaceChildren();
  const placeholder=node('option',list.length?'Selecciona una pauta':'No hay pautas guardadas',catalog);
  placeholder.value='';
  for(const item of list){const option=node('option',item.label,catalog);option.value=item.id;}
  if(list.some(item=>item.id===previous))catalog.value=previous;
  el('select').disabled=!catalog.value;
  catalog.onchange=()=>{el('select').disabled=!catalog.value;};
}
async function agendaSelected(){
  dirty=false;
  await refresh();
  window.dispatchEvent(new CustomEvent('review-agenda-selected',{detail:state}));
  status('Pauta cargada. Revisa los objetivos.');
}
const bind=(id,fn)=>el(id).onclick=()=>Promise.resolve().then(fn).catch(e=>status(e.message));
bind('auto',async()=>{const d=await api('auto',{client:el('client').value});if(d.loaded){await agendaSelected();return;}await refreshCatalog();status(d.matches.length>1?'Hay varias coincidencias. Selecciona una pauta de la lista.':'No se cargó una pauta automáticamente. Selecciona una de la lista o importa un archivo JSON.');});
bind('select',async()=>{if(!el('catalog').value)return;await api('select',{name:el('catalog').value,client:el('client').value});await agendaSelected();});bind('save',async()=>{await api('agenda',{client:el('client').value,purpose:el('purpose').value,context:el('context').value,objectives:el('objectives').value.split('\\n').filter(t=>t.trim()).map((text,i)=>({id:state.agenda?.objectives[i]?.id||'objetivo-'+(i+1),text:text.trim(),priority:state.agenda?.objectives[i]?.priority||2}))});dirty=false;await refresh();window.dispatchEvent(new CustomEvent('review-agenda-confirmed',{detail:state}));});bind('import',async()=>{await api('transcript-import',{text:el('transcript').value,coverage:el('coverage').value});await refresh();window.dispatchEvent(new CustomEvent('review-imported',{detail:state}));});bind('review',async()=>{const d=await api('reviews',{});status('Revisión '+d.status+'. Actualiza para ver resultado.');});bind('cancel',async()=>{await api('cancel',{});await refresh();});bind('refresh',refresh);bind('export',()=>{const r=state.reviews.slice().reverse().find(r=>r.status==='completed');if(!r)throw Error('No hay informe');const url=URL.createObjectURL(new Blob([JSON.stringify(r,null,2)],{type:'application/json'}));const a=document.createElement('a');a.href=url;a.download='revision-'+r.id+'.json';a.click();URL.revokeObjectURL(url);});bind('speak',()=>{const r=state.reviews.slice().reverse().find(r=>r.status==='completed'&&!r.stale);if(!r)throw Error('No hay resumen vigente');speechSynthesis.speak(new SpeechSynthesisUtterance(r.report.spokenSummary));});
el('agenda-file').onchange=async()=>{
  const input=el('agenda-file'),file=input.files[0];
  if(!file)return;
  input.disabled=true;
  try{
    if(file.size>500000)throw Error('La pauta debe pesar menos de 500 KB.');
    let agenda;
    try{agenda=JSON.parse((await file.text()).replace(/^\uFEFF/,''));}
    catch{throw Error('El archivo no contiene JSON válido.');}
    if(!agenda||typeof agenda.client!=='string'||!agenda.client.trim()||!Array.isArray(agenda.objectives))
      throw Error('La pauta JSON debe incluir cliente y objetivos.');
    await api('agenda',agenda);
    await agendaSelected();
    await refreshCatalog();
  }catch(e){status(e.message);}
  finally{input.value='';input.disabled=false;}
};
window.reviewPanel={refresh,refreshCatalog,isCurrent:()=>selectedCall==='current',selectCall:async id=>{selectedCall=id;dirty=false;await refresh();},state:()=>state};
for(const id of ['client','purpose','objectives','context'])el(id).oninput=()=>{dirty=true;};
refreshCatalog().catch(e=>status(e.message));refresh().catch(e=>status(e.message));
window.addEventListener('copilot-event',e=>{const d=e.detail;if(d.reset||d.reviewCompleted||d.reviewFailed)refresh().catch(err=>status(err.message));});
})();
</script>`;
