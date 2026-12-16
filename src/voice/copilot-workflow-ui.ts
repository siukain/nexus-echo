import {navigation,navigationStyle,dashboardStyle,workspaceHeader,themeControlsScript,wasmWorkspace} from './copilot-navigation.js';
import {microphoneScript} from './copilot-microphone-ui.js';
/** Progressive meeting workspace; existing capture and SSE nodes retain their handlers. */

export const copilotWorkflowUI = `<style id="cw-style">

:root{--ink:#142735;--muted:#697780;--green:#09866e;--line:#e2e8e5;--paper:#fff;--surface:#f5f7f4}

html{scrollbar-gutter:stable}body{display:block!important;width:100%;align-items:stretch!important;background:var(--surface)!important;color:var(--ink)!important;font:15px/1.5 Arial,Helvetica,sans-serif!important;padding:0!important;margin:0!important;overflow-x:hidden}

body>h1,.layout{display:none!important}button,input,select,textarea{font:inherit!important;box-sizing:border-box;max-width:100%}button{background:#fff!important;color:var(--ink)!important;border:1px solid var(--line)!important;border-radius:8px!important;padding:10px 16px!important;cursor:pointer}button:hover{border-color:var(--green)!important}button:focus-visible,input:focus-visible,textarea:focus-visible,select:focus-visible{outline:3px solid #6fbdad;outline-offset:2px}input,select,textarea{background:#fff!important;color:var(--ink)!important;border:1px solid #ced8d3!important;border-radius:7px!important;padding:10px!important}label{display:block;color:var(--muted);font-size:13px;margin:12px 0 6px}#cw-title:focus{outline:none}#cw-title:focus-visible{outline:2px solid var(--green);outline-offset:5px}h1,h2,h3,h4{text-transform:none!important;text-shadow:none!important;letter-spacing:normal!important;color:var(--ink)!important;font-weight:600}a{color:var(--green)}.hint{color:var(--muted)!important;max-width:100%}

#cw-shell{width:100%;min-width:0;align-items:start;text-align:left;display:grid;grid-template-columns:190px minmax(0,1fr);min-height:100vh}#cw-top{display:flex;justify-content:space-between;align-items:center;border-bottom:1px solid var(--line);padding-bottom:22px}#cw-stepper{display:flex;gap:18px}#cw-stepper button{border:0!important;background:transparent!important;color:var(--muted)!important;padding:8px!important}#cw-stepper .active{color:var(--green)!important;font-weight:bold}#cw-stepper span{border-radius:50%;border:1px solid currentColor;width:25px;height:25px;display:inline-flex;align-items:center;justify-content:center;margin-right:6px}#cw-title{font-size:28px;margin:30px 0 6px}.cw-grid{display:grid;grid-template-columns:minmax(0,1.6fr) minmax(270px,1fr);gap:24px;align-items:start}.cw-card{background:#fff;border:1px solid var(--line);border-radius:13px;padding:24px;margin-bottom:20px;min-width:0}.cw-card h2{font-size:18px;margin:0 0 18px}.cw-primary{background:var(--green)!important;color:#fff!important;border-color:var(--green)!important;font-weight:600!important}.cw-secondary{font-size:13px}.cw-row{display:flex;gap:10px;align-items:center;flex-wrap:wrap}.cw-wide{width:100%}.cw-note{color:var(--muted);font-size:13px}.cw-pill{background:#e7f4ef;color:#087561;border-radius:20px;padding:4px 10px;font-size:12px}.cw-objective{display:flex;gap:12px;padding:12px 0;border-bottom:1px solid #eef2ef;align-items:center}.cw-objective select{width:140px;font-size:12px!important}.cw-objective p{margin:0;flex:1}#cw-live #adviceCard{background:#fff!important;border:1px solid var(--line)!important;border-top:4px solid var(--green)!important;border-radius:13px;padding:30px;text-align:left!important}#cw-live #advice{font-size:24px!important;line-height:1.5;color:var(--ink)!important;min-height:65px}#cw-live .label{color:var(--muted)!important;font-size:12px!important;letter-spacing:.06em}.supportGrid{display:block!important}.supportGrid section{border-color:var(--line)!important}.supportGrid h3{color:var(--muted)!important}.supportGrid section:first-child p{font-size:19px;color:var(--green)}#cw-live #latency{color:var(--muted);font-size:11px}#cw-ask #askForm{margin:0;display:flex}#cw-ask input{min-width:0;width:100%}#cw-ask #ptt{margin-bottom:14px;font-size:12px!important;padding:7px 10px!important;color:var(--muted)!important}#cw-live .panel{background:#fff!important;border-color:var(--line)!important;color:var(--ink)!important}#cw-toolbar{position:sticky;bottom:0;background:#fff;border:1px solid var(--line);border-radius:10px;padding:14px 20px;display:flex;align-items:center;gap:12px;flex-wrap:wrap;box-shadow:0 -4px 20px #173c2310;margin-top:24px}#cw-toolbar #toggle{margin-left:auto}#cw-toolbar #status{font-size:13px;color:var(--muted)}#cw-timer{font-variant-numeric:tabular-nums;color:var(--muted)}#cw-prep-settings input,#cw-prep-settings textarea{width:100%}#cw-import details,#cw-transcript details{padding:16px;background:white;border:1px solid var(--line);border-radius:10px}#cw-transcript #transcript{max-height:230px;overflow:auto;white-space:pre-wrap;color:var(--ink)}#cw-drawer{position:fixed;right:0;top:0;bottom:0;width:min(480px,100%);background:#fff;z-index:100;padding:26px;box-sizing:border-box;box-shadow:-12px 0 60px #122d3028;overflow:auto}#cw-drawer #sidebar{width:100%!important;min-width:0!important;max-width:100%!important;border:0!important;padding:0!important;background:white!important}#cw-drawer .row{display:flex;flex-wrap:wrap;width:100%;gap:8px}#cw-drawer textarea,#cw-drawer input,#cw-drawer select{width:100%}#cw-drawer .sidebarLabel{color:var(--ink)}#meeting-review-panel{margin:0!important;border:0!important;padding:0!important}#meeting-review-panel>h2,#meeting-review-panel>p:first-of-type{display:none}#mr-report{background:white;padding:24px;border:1px solid var(--line);border-radius:12px}#mr-report:empty{display:none}#mr-sources{max-height:400px;overflow:auto}#mr-report th,#mr-report td{padding:10px 8px;border-bottom:1px solid var(--line);text-align:left;vertical-align:top;overflow-wrap:anywhere}#mr-report h3{border-top:1px solid var(--line);padding-top:18px}#cw-status{margin:0 0 12px;color:var(--muted);font-size:13px}#cw-history button{width:100%;text-align:left;margin:6px 0}#cw-agreements li{margin-bottom:10px}#cw-error{color:#a63030}#cw-readiness p{margin:8px 0}#cw-status:empty{display:none}.cw-hidden,[hidden]{display:none!important}

@media(max-width:900px){#cw-shell{grid-template-columns:78px minmax(0,1fr)}.cw-grid{grid-template-columns:1fr}#cw-stepper{gap:3px}#cw-stepper button{font-size:12px!important}#cw-stepper span{margin-right:3px}}

@media(max-width:520px){#cw-shell{grid-template-columns:1fr}#cw-top{display:block}#cw-stepper{justify-content:space-between}.cw-card{padding:18px}#cw-title{font-size:24px}#cw-live #advice{font-size:21px!important}#cw-live #adviceCard{padding:22px}.cw-objective{align-items:flex-start;flex-wrap:wrap}.cw-objective select{width:100%}#cw-toolbar{position:static;padding:12px}#cw-toolbar button{flex:1}#cw-stepper span{width:20px;height:20px}#cw-ask #askForm{flex-wrap:wrap}#cw-ask #askForm button{width:100%}}


#cw-nav,#cw-nav *{box-sizing:border-box}
#cw-toolbar{z-index:10}
#cw-live-agenda textarea,#cw-response-draft textarea{width:100%;min-height:110px;resize:vertical}
#cw-guide{width:min(440px,calc(100% - 32px));box-sizing:border-box;padding:26px;border:1px solid var(--line);border-radius:14px;color:var(--ink);text-align:left}
#cw-guide::backdrop{background:#11263299}

:root{--ink:#142735;--green:#087a69;--surface:#f7f8f5}

#cw-top{gap:16px}#cw-title{font-size:clamp(25px,3.1vw,38px);line-height:1.16}
#cw-prepare .cw-card,#cw-live .cw-card{box-shadow:0 2px 8px #14273508}
#cw-prep-settings #clientPanel{max-width:none;padding:0;margin:0;border:0;background:none;box-shadow:none}
#cw-prep-settings #clientPanel>.label{display:none}#cw-prep-settings #clientPanel .row{display:flex;gap:8px;flex-wrap:wrap}
#cw-prep-settings #clientKey{flex:1;width:auto;min-width:140px}#cw-prep-settings #clientLoadBtn{background:var(--green)!important;color:white!important}
#cw-objectives-preview .cw-objective{border:1px solid var(--line);border-radius:8px;padding:10px 12px;margin-bottom:8px}
.cw-check-line{display:flex;justify-content:space-between;align-items:center;gap:8px;border-bottom:1px solid var(--line);padding:8px 0}
.cw-check-line[data-ready=true]::after,.cw-check-line[data-ready=false]::after{content:'';width:9px;height:9px;border-radius:50%;background:#1d8958;flex:none}
.cw-check-line[data-ready=false]::after{background:#ae483d}
.cw-primary-actions{border-top:1px solid var(--line);margin-top:14px;padding-top:14px}
#cw-import-open{margin-top:8px}
#cw-readiness .cw-mic-actions{display:flex;flex-wrap:wrap;gap:8px;margin:10px 0}
#cw-readiness #cw-mic-level{display:block;margin:0}
#cw-readiness #cw-mic-status{font-size:13px;color:var(--muted);margin:8px 0 12px}
#cw-readiness .cw-check-line{margin:0;padding:10px 0;min-height:40px}
#cw-readiness #cw-check{margin-top:12px}
#cw-readiness .cw-primary-actions{display:grid;gap:8px}
#cw-readiness .cw-primary-actions button{margin:0!important}

#cw-drawer{position:static;inset:auto;width:100%;padding:22px;overflow:visible;box-shadow:none;margin-top:16px}
#cw-drawer #sidebar{display:block!important;overflow:visible}
#cw-drawer details{margin:10px 0}
#cw-review-host>button{margin-bottom:12px}
#cw-history-list button{display:flex;justify-content:space-between;gap:8px;flex-wrap:wrap}
#cw-pautas #cw-catalog-host{display:grid;gap:10px;max-width:620px}
#cw-pautas #cw-catalog-host label{margin:4px 0}
@media(max-width:520px){}

#cw-workspace .cw-section-heading{padding-bottom:14px;margin-bottom:16px;border-bottom:1px solid var(--line)}
#cw-workspace .cw-section-heading h2{margin:0 0 4px}
#cw-workspace .cw-section-heading p{margin:0;color:var(--muted)}
#cw-workspace #cw-history-list button{padding:14px 16px!important;background:#f8f9fd!important;margin:0 0 8px}
.cw-empty{padding:24px;margin:0;text-align:center;color:var(--muted);background:#f7f8fc;border-radius:8px}
#cw-workspace #cw-catalog-host{grid-template-columns:minmax(0,1fr) auto}
#cw-catalog-host label{grid-column:1/-1}
#cw-workspace #cw-suggestion>.cw-card{border-top:3px solid #4542be}
#cw-workspace #screen-recording-panel{background:#f7f8fc;border-color:var(--line)!important;margin:16px 0 0!important}
@media(max-width:700px){#cw-workspace #cw-catalog-host{grid-template-columns:1fr}}
</style>

${navigationStyle}
${dashboardStyle}
<div id="cw-shell">${navigation("meetings")}<main id="cw-workspace" class="workspace-frame">${workspaceHeader("Reuniones")}


<h1 class="workspace-title" id="cw-title">Prepara tu próxima reunión</h1><p id="cw-status" class="cw-note" role="status"></p>

<div id="cw-top" class="cw-card"><button id="cw-quick-settings" class="cw-secondary" aria-controls="cw-drawer" aria-expanded="false">Controles de reunión</button><div id="cw-stepper"><button data-phase="prepare"><span>1</span>Preparar</button><button data-phase="live"><span>2</span>Acompañar</button><button data-phase="review"><span>3</span>Revisar</button></div></div>
<section id="cw-prepare"><div class="cw-grid"><div><div class="cw-card" id="cw-prep-settings"><h2>Cliente o proyecto</h2></div><div class="cw-card"><div class="cw-row"><h2 style="flex:1;margin:0">Pauta de la reunión</h2><button id="cw-change">Buscar pautas</button><button id="cw-edit" aria-controls="cw-agenda-editor" aria-expanded="false">Editar pauta</button></div><p class="cw-note" id="cw-agenda-label">Selecciona un cliente para recuperar su pauta.</p><div id="cw-objectives-preview"></div><button id="cw-all" hidden>Ver todos los objetivos</button><div id="cw-prep-agenda"></div><div id="cw-agenda-editor" hidden></div></div></div><aside><div class="cw-card" id="cw-readiness"><h2>Antes de empezar</h2><label for="cw-mic-select">Tu micrófono</label><select id="cw-mic-select" style="width:100%"><option value="">Predeterminado del sistema</option></select><div class="cw-mic-actions"><button id="cw-mic-test">Probar micrófono</button><button id="cw-mic-refresh">Actualizar lista</button></div><meter id="cw-mic-level" min="0" max="100" value="0" aria-label="Nivel de tu micrófono" style="width:100%"></meter><p id="cw-mic-status" role="status">Selecciona y prueba tu micrófono antes de empezar.</p><p class="cw-check-line" id="cw-mic-ready">Micrófono · permiso por comprobar</p><p class="cw-check-line" id="cw-backend-ready">Asistente · por comprobar</p><p class="cw-check-line" id="cw-stt-ready">Transcripción · por comprobar</p><p class="cw-check-line" id="cw-agenda-ready">Pauta · sin confirmar</p><button id="cw-check" class="cw-secondary">Comprobar servicios</button><div class="cw-primary-actions"><button id="cw-start" class="cw-primary cw-wide">Empezar reunión</button><button id="cw-new-prep" class="cw-wide cw-secondary" style="margin-top:10px">Nueva reunión</button><p id="cw-existing-session" class="cw-note" hidden></p><p class="cw-note">Se solicitará micrófono y audio de la llamada. Los consejos de voz comienzan apagados.</p><button id="cw-import-open" class="cw-wide">Importar transcripción</button></div></div></aside></div></section>

<section id="cw-live" hidden><div class="cw-grid"><div id="cw-live-main"><div id="cw-suggestion"></div><div class="cw-card" id="cw-ask"><h2>¿Necesitas ayuda ahora?</h2></div><details class="cw-card" id="cw-response-draft"><summary>Preparar mi respuesta</summary><label for="cw-reply">Borrador de respuesta</label><textarea id="cw-reply"></textarea><div class="cw-row"><button id="cw-use-advice">Usar sugerencia actual</button><button id="cw-copy-reply">Copiar respuesta</button></div><p class="cw-note">El borrador se conserva mientras esta pestaña siga abierta.</p><p id="cw-reply-status" role="status"></p></details><div id="cw-transcript"></div></div><aside><div class="cw-card"><div class="cw-row"><h2 style="flex:1">Tu pauta</h2><button id="cw-live-edit" aria-controls="cw-agenda-editor" aria-expanded="false" class="cw-secondary">Editar pauta</button><button id="cw-edit-progress" class="cw-secondary">Editar avance</button></div><p class="cw-note">Avance marcado por ti. Puedes corregirlo; no representa cumplimiento verificado.</p><div id="cw-progress"></div><div id="cw-live-agenda"></div></div><div class="cw-card"><h2>Acuerdos detectados</h2><span class="cw-pill">Por confirmar</span><div id="cw-agreements"><p class="cw-note">Todavía no hay acuerdos detectados.</p></div></div></aside></div><div id="cw-toolbar"><span id="cw-capture-state">Audio · detenido</span><span id="cw-active-mic" class="cw-note">Micrófono sin comprobar</span><span id="cw-timer">00:00</span><label class="cw-row" style="margin:0"><input id="cw-voice" type="checkbox">Voz: solo alertas críticas</label><button id="cw-pause">Pausar</button><button id="cw-end" class="cw-primary">Terminar y revisar</button></div></section>

<section id="cw-review" hidden><div id="cw-review-host" class="cw-card"></div></section><section id="cw-pautas" hidden class="cw-card"><div class="cw-section-heading"><h2>Biblioteca de pautas</h2><p>Busca una pauta por cliente o selecciona una existente para cargarla.</p></div><div id="cw-catalog-host"></div></section><section id="cw-history" hidden class="cw-card"><div class="cw-section-heading"><h2>Reuniones guardadas</h2><p>Selecciona una reunión para abrir sus fuentes e informes.</p></div><div id="cw-history-list"></div></section><div id="cw-import" hidden class="cw-card"><h2>Importar una conversación</h2><p class="cw-note">Reemplaza explícitamente la transcripción de esta llamada. Confirma cobertura y hablantes.</p></div><div id="cw-error"></div>

<section id="cw-drawer" class="cw-card" aria-label="Controles de reunión" hidden><div class="cw-row"><h2 style="flex:1">Controles de reunión</h2><button id="cw-close">Cerrar controles</button></div><div id="cw-settings-host"></div></section></main></div>

<dialog id="cw-guide" aria-labelledby="cw-guide-title" aria-describedby="cw-guide-text">
  <p id="cw-guide-step" aria-live="polite"></p>
  <h2 id="cw-guide-title"></h2>
  <p id="cw-guide-text"></p>
  <div class="cw-row">
    <button id="cw-guide-back" type="button" disabled>Anterior</button>
    <button id="cw-guide-next" type="button" class="cw-primary">Continuar</button>
    <button id="cw-guide-skip" type="button">Omitir</button>
  </div>
</dialog>

<script>
${themeControlsScript}

(()=>{const $=id=>document.getElementById(id);if(new URLSearchParams(location.search).get('speaker')==='cliente'){document.body.classList.add('mc-listener');$('cw-style').remove();$('cw-shell').remove();$('cw-guide').remove();return;}const requestedView=new URLSearchParams(location.search).get('view');let firstState=true,editProgress=false,hasSuggestion=false;let state=null,view='prepare',all=false,health=null,startedAt=null,elapsedMs=0,running=false,busy=false;const notify=t=>$('cw-status').textContent=t;

${wasmWorkspace ? '' : microphoneScript}
const icon='<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true"><rect x="4" y="4" width="16" height="16" rx="4"/><path d="M8 9h8M8 13h6M8 17h4"/></svg>';

for(const [id,action] of [['meetings',currentMeeting],['pautas',openCatalog],['history',()=>show('history')]]){
  $('cw-nav-'+id).onclick=e=>{
    if(e.ctrlKey||e.metaKey||e.shiftKey||e.altKey)return;
    e.preventDefault();
    Promise.resolve(action()).catch(()=>notify('No se pudo abrir esta sección.'));
  };
}

function move(id,target){const node=$(id);if(node)$(target).append(node);}

function wrap(id,target){const n=$(id);if(!n)return;const d=document.createElement('details');const summary=document.createElement('summary');summary.textContent='Ver transcripción';d.append(summary,n);$(target).append(d);}

move('sidebar','cw-settings-host');move('clientPanel','cw-prep-settings');move('mr-purpose','cw-agenda-editor');const purposeLabel=document.createElement('label');purposeLabel.textContent='Tipo de reunión';$('cw-agenda-editor').insertBefore(purposeLabel,$('mr-purpose'));const resultLabel=document.createElement('label');resultLabel.textContent='Objetivo esperado';resultLabel.htmlFor='mr-context';$('cw-prep-settings').append(resultLabel);move('mr-context','cw-prep-settings');$('mr-context').placeholder='¿Qué resultado esperas conseguir?';move('mr-objectives','cw-agenda-editor');move('mr-save','cw-agenda-editor');move('mr-catalog','cw-catalog-host');move('mr-import-agenda','cw-catalog-host');move('mr-select','cw-catalog-host');move('mr-auto','cw-catalog-host');move('mr-client','cw-catalog-host');$('mr-client').setAttribute('aria-label','Buscar pauta por cliente');$('mr-client').placeholder='Buscar por cliente';const catalogLabel=document.createElement('label');catalogLabel.textContent='Buscar por cliente';catalogLabel.htmlFor='mr-client';$('cw-catalog-host').insertBefore(catalogLabel,$('mr-client')); move('meeting-review-panel','cw-review-host');move('adviceCard','cw-suggestion');$('adviceCard').hidden=true;const suggestion=document.createElement('div');suggestion.className='cw-card';suggestion.innerHTML='<span id="cw-suggestion-kind" class="cw-note">Sugerencia actual</span><p id="cw-current-advice" style="font-size:25px;line-height:1.5;margin:18px 0">Aún no hay sugerencias. Inicia la captura para acompañar la conversación.</p><details id="cw-support-details"><summary>Más contexto</summary><div id="cw-support-content"></div></details>';$('cw-suggestion').append(suggestion);const readingControls=$('advice-reading-controls');if(readingControls)suggestion.append(readingControls);move('ptt','cw-ask');move('askForm','cw-ask');wrap('transcript','cw-transcript');move('error','cw-error');for(const [id,label]of [['mr-transcript','Transcripción'],['mr-coverage','Cobertura']]){const l=document.createElement('label');l.textContent=label;l.htmlFor=id;$('cw-import').append(l);move(id,'cw-import');$(id).setAttribute('aria-label',label);}move('mr-import','cw-import');const closeImport=document.createElement('button');closeImport.textContent='Cancelar importación';closeImport.onclick=()=>{$('cw-import').hidden=true;};$('cw-import').append(closeImport);for(const [id,title]of [['memoryPanel','Memoria de la llamada'],['deepInsight','Análisis profundo'],['adviceLog','Historial de consejos']]){const d=document.createElement('details');const summary=document.createElement('summary');summary.textContent=title;d.append(summary,$(id));$('cw-settings-host').append(d);}move('deepBtn','cw-settings-host');move('resetBtn','cw-settings-host');const newMeeting=document.createElement('button');newMeeting.textContent='Nueva reunión';newMeeting.onclick=()=>{$('resetBtn').click();};$('cw-new-prep').onclick=()=>{$('resetBtn').click();};$('cw-review-host').insertBefore(newMeeting,$('meeting-review-panel'));move('contextPanel','cw-settings-host');move('voiceViz','cw-settings-host');$('voiceViz').hidden=true;move('status','cw-toolbar');$('mr-status').hidden=true;$('meeting-review-panel').querySelectorAll('label').forEach(label=>{if(!label.querySelector('input,select,textarea'))label.remove();});new MutationObserver(()=>{const text=$('mr-status').textContent;notify(text.startsWith('Codex /')?(state?.agenda?.objectives.length?'Pauta cargada. Revisa los objetivos antes de comenzar.':'Carga una pauta o define tus objetivos.') : text);}).observe($('mr-status'),{childList:true,subtree:true});$('mr-context').setAttribute('aria-label','Resultado esperado');$('mr-purpose').setAttribute('aria-label','Propósito');$('mr-objectives').setAttribute('aria-label','Objetivos de pauta');$('cw-prep-settings').querySelectorAll('details,.hint').forEach(e=>e.hidden=true);const clientLabel=$('clientPanel').querySelector('.label');if(clientLabel)clientLabel.textContent='Cliente o proyecto';const previousDetails=$('previousMemory').parentElement;if(previousDetails)$('cw-settings-host').append(previousDetails);$('clientKey').placeholder='Ej. DemoCliente';$('clientKey').addEventListener('input',()=>{$('mr-client').value=$('clientKey').value;});$('clientLoadBtn').textContent='Cargar pauta';$('ptt').textContent='Necesito una sugerencia';$('mr-save').textContent='Guardar objetivos';$('mr-review').textContent='Revisar reunión';

function drawer(open,focus=true){
  const panel=$('cw-drawer');
  panel.hidden=!open;
  $('cw-quick-settings').setAttribute('aria-expanded',String(open));
  if(open&&focus)$('cw-close').focus();
  else if(focus)$('cw-quick-settings').focus();
}
$('cw-quick-settings').onclick=()=>drawer($('cw-drawer').hidden);
$('cw-close').onclick=()=>drawer(false);
document.addEventListener('keydown',e=>{if(e.key==='Escape'&&!$('cw-drawer').hidden)drawer(false);});

async function api(action,body){const id=state?.callId||'current';const r=await fetch('/meeting-review/'+id+'/'+action,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});const d=await r.json();if(!r.ok)throw Error(d.error);return d;}

function show(next){if(next==='history'&&running){notify('Pausa la captura antes de consultar otra reunión.');return;}if(next!==view){if(next!=='live')window.dispatchEvent(new CustomEvent('copilot-leave-live'));drawer(false,false);}view=next;const library=next==='pautas'||next==='history';$('cw-stepper').hidden=library;$('cw-quick-settings').hidden=library;$('cw-top').hidden=library;$('workspace-section').textContent=next==='pautas'?'Biblioteca':next==='history'?'Archivo':'Reuniones';const recorder=$('screen-recording-panel');if(recorder)$(next==='live'?'cw-live':next==='review'?'cw-review-host':'cw-settings-host').append(recorder);const editor=$('cw-agenda-editor');const target=$(next==='live'?'cw-live-agenda':'cw-prep-agenda');if(editor.parentElement!==target){target.append(editor);editor.hidden=true;$('cw-edit').setAttribute('aria-expanded','false');$('cw-live-edit').setAttribute('aria-expanded','false');}if(next==='live'){editor.prepend(resultLabel,$('mr-context'));}else{$('cw-prep-settings').append(resultLabel,$('mr-context'));}$('cw-import').hidden=true;for(const id of ['prepare','live','review','pautas','history'])$('cw-'+id).hidden=id!==next;document.querySelectorAll('#cw-stepper button').forEach(b=>b.classList.toggle('active',b.dataset.phase===next));document.querySelectorAll('#cw-nav a').forEach(link=>{if(link.id==='cw-nav-'+(next==='pautas'||next==='history'?next:'meetings'))link.setAttribute('aria-current','page');else link.removeAttribute('aria-current');});$('cw-title').textContent=next==='live'?'Reunión con '+(state?.agenda?.client||$('clientKey').value||'cliente'):next==='review'?'Revisa tu reunión':next==='prepare'?'Prepara tu próxima reunión':next==='history'?'Tus reuniones anteriores':'Tus pautas';if(next==='history')history().catch(()=>{$('cw-history-list').textContent='No se pudo cargar el historial. Vuelve a abrirlo para reintentar.';});$('cw-title').tabIndex=-1;if(state)$('cw-title').focus({preventScroll:true});}

document.querySelectorAll('#cw-stepper button').forEach(b=>b.onclick=async()=>{await window.reviewPanel.selectCall('current');state=window.reviewPanel.state();show(b.dataset.phase);});

async function history(){const host=$('cw-history-list');host.textContent='Cargando reuniones…';const r=await fetch('/meeting-review/history');if(!r.ok)throw Error();const list=await r.json();host.replaceChildren();if(!list.length){const empty=document.createElement('p');empty.className='cw-empty';empty.textContent='Aún no hay reuniones guardadas.';host.append(empty);}for(const item of list){const b=document.createElement('button');const title=document.createElement('strong');title.textContent=item.client;const meta=document.createElement('span');meta.className='cw-note';meta.textContent=(item.startedAt?new Date(item.startedAt).toLocaleDateString('es-CL'):'Sin fecha')+' · '+item.reviews+' '+(item.reviews===1?'revisión':'revisiones');b.append(title,meta);b.onclick=async()=>{if(running){notify('Pausa la captura antes de abrir una reunión histórica.');return;}await window.reviewPanel.selectCall(item.callId);show('review');notify('Informe histórico. Las fuentes originales se conservan.');};host.append(b);}}

function objectives(){if(!state)return;const items=state.agenda?.objectives||[];const preview=$('cw-objectives-preview');preview.replaceChildren();for(const o of items.slice(0,all?items.length:4)){const p=document.createElement('div');p.className='cw-objective';p.textContent='○  '+o.text;preview.append(p);}$('cw-all').hidden=items.length<=4;$('cw-all').textContent=all?'Mostrar menos':'Ver los '+items.length+' objetivos';$('cw-agenda-label').textContent=state.agenda?state.agenda.client+' · '+items.length+' objetivos'+(state.agendaSource?' · Cargada desde Pautas':' · Pauta de sesión'):'No hay pauta cargada';$('cw-agenda-ready').textContent='Pauta · '+(items.length?'cargada ('+items.length+' objetivos)':'pendiente de objetivos');const host=$('cw-progress');host.replaceChildren();for(const o of items){const row=document.createElement('div');row.className='cw-objective';const p=document.createElement('p');p.textContent=o.text;row.append(p);const select=document.createElement('select');select.setAttribute('aria-label','Avance: '+o.text);for(const [value,label]of [['pending','Pendiente'],['partial','En conversación'],['done','Marcado por mí']]){const option=document.createElement('option');option.value=value;option.textContent=label;select.append(option);}select.value=state.workflow.progress[o.id]||'pending';select.hidden=!editProgress;const mark=document.createElement('span');mark.className='cw-pill';mark.textContent=select.value==='done'?'Tratado por mí':select.value==='partial'?'En foco':'Por cubrir';mark.hidden=editProgress;row.prepend(mark);select.onchange=()=>saveWorkflow({progress:{...state.workflow.progress,[o.id]:select.value}}).catch(e=>notify(e.message));row.append(select);host.append(row);}}

async function saveWorkflow(extra={}){const value={...state.workflow,elapsedMs:elapsedMs+(running&&startedAt?Date.now()-startedAt:0),startedAt,running,...extra};state=await api('workflow',value);objectives();return state;}

window.addEventListener('review-state',e=>{state=e.detail;if(window.reviewPanel.isCurrent()&&!$('clientKey').value&&state.agenda?.client)$('clientKey').value=state.agenda.client;const existing=window.reviewPanel.isCurrent()&&state.segments.length>0;$('cw-existing-session').hidden=!existing;$('cw-existing-session').textContent=existing?'Esta sesión ya contiene una conversación. Puedes continuarla o usar Nueva reunión para archivarla y empezar sin mezclar fuentes.':'';$('cw-start').textContent=existing?'Continuar reunión':'Empezar reunión';if(!running){elapsedMs=state.workflow.elapsedMs;startedAt=null;if(state.workflow.running){state.workflow.running=false;state.workflow.startedAt=null;api('workflow',state.workflow).catch(e=>notify(e.message));}};objectives();if(firstState){firstState=false;if(requestedView==='pautas'||requestedView==='history')show(requestedView);else show(state.workflow.phase);}});

$('cw-edit-progress').onclick=()=>{editProgress=!editProgress;$('cw-edit-progress').textContent=editProgress?'Listo':'Editar avance';objectives();};$('cw-all').onclick=()=>{all=!all;objectives();};$('cw-edit').onclick=function(){$('cw-agenda-editor').hidden=!$('cw-agenda-editor').hidden;const open=!$('cw-agenda-editor').hidden;$('cw-edit').setAttribute('aria-expanded',String(open));$('cw-live-edit').setAttribute('aria-expanded',String(open));if(open)$('mr-objectives').focus();};$('cw-live-edit').onclick=$('cw-edit').onclick;
const drafts=new Map();
let draftCall=null, suggestedReply='';
const reply=$('cw-reply');
reply.oninput=()=>{if(draftCall)drafts.set(draftCall,reply.value);};
window.addEventListener('review-state',e=>{
  if(!window.reviewPanel.isCurrent()||draftCall===e.detail.callId)return;
  draftCall=e.detail.callId;
  reply.value=drafts.get(draftCall)||'';
  $('cw-reply-status').textContent='';
});
$('cw-use-advice').onclick=()=>{
  if(!hasSuggestion){$('cw-reply-status').textContent='Todavía no hay una sugerencia.';return;}
  if(reply.value.trim()&&!confirm('¿Reemplazar el borrador por la sugerencia actual?'))return;
  reply.value=suggestedReply||$('cw-current-advice').textContent;
  reply.oninput();
  reply.focus();
};
$('cw-copy-reply').onclick=async()=>{
  if(!reply.value.trim())return;
  try{await navigator.clipboard.writeText(reply.value);$('cw-reply-status').textContent='Respuesta copiada.';}
  catch{reply.select();$('cw-reply-status').textContent='Texto seleccionado. Usa el atajo de copiar.';}
};
$('cw-change').onclick=openCatalog;$('cw-import-open').onclick=()=>{$('cw-import').hidden=false;$('mr-transcript').focus();};window.addEventListener('review-imported',()=>show('review'));window.addEventListener('review-agenda-selected',e=>{if(!e.detail.agenda)return;if(!e.detail.segments.length)$('clientKey').value=e.detail.agenda.client;show('prepare');});

async function check(mic=false){try{const r=await fetch('/health');health=await r.json();const assistant=$('cw-backend-ready'),transcript=$('cw-stt-ready');
const name={ollama:'Ollama',openai:'OpenAI',openrouter:'OpenRouter',codex:'Codex',cli:'Claude CLI'}[health.brain]||'Asistente';
const ready=health.transcriptionReady??(health.diarize==='up');
assistant.textContent=name+' · '+(health.brainReady?'disponible':'no disponible');
transcript.textContent=(health.transcriptionMode==='realtime'?'Transcripción Realtime':'Whisper')+' · '+(ready?'disponible':'no disponible');
assistant.setAttribute('data-ready',String(!!health.brainReady));
transcript.setAttribute('data-ready',String(!!ready));if(mic){await window.copilotMicrophone.test();}}catch(e){health=null;notify(e.message);$('cw-backend-ready').textContent='Asistente · no se pudo comprobar';$('cw-stt-ready').textContent='Transcripción · por comprobar';$('cw-backend-ready').setAttribute('data-ready','');$('cw-stt-ready').setAttribute('data-ready','');}}

$('cw-check').onclick=()=>check();check();

async function syncLiveContext(){const r=await fetch('/context');if(!r.ok)throw Error('No se pudo recuperar contexto de la pauta');const data=await r.json();$('contextInput').value=data.context||'';}

async function beginMeetingCapture(){try{await window.copilotCapture.selectDisplay?.();await window.copilotCapture.start();if(!window.copilotScreenRecorder)throw Error('Grabador no disponible; recarga la página.');if(!window.copilotScreenRecorder.active)await window.copilotScreenRecorder.start();}catch(error){await window.copilotScreenRecorder?.stop().catch(()=>{});await window.copilotCapture.pause().catch(()=>{});throw Error('No se pudo iniciar captura y grabación: '+error.message);}}
async function start(){if(busy)return;const draft={client:$('clientKey').value.trim(),purpose:$('mr-purpose').value,context:$('mr-context').value,objectives:$('mr-objectives').value};busy=true;$('cw-start').disabled=true;try{if(!draft.objectives.trim()||!draft.client)throw Error('Carga una pauta y un cliente antes de empezar.');await window.copilotCapture.selectDisplay?.();await window.reviewPanel.selectCall('current');state=window.reviewPanel.state();if(!draft.objectives.trim())throw Error('Carga y confirma una pauta con objetivos antes de empezar.');const client=draft.client;if(!client)throw Error('Indica el cliente antes de comenzar.');const callResponse=await fetch('/state');if(!callResponse.ok)throw Error('No se pudo comprobar la sesión actual.');const callSnapshot=await callResponse.json();const legacyContinuation=!callSnapshot.clientKey&&state.segments.length>0&&state.agenda?.client===client;if(!legacyContinuation){const loaded=await fetch('/client',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({key:client})});if(!loaded.ok)throw Error((await loaded.text())+' Usa Nueva reunión para archivar la sesión actual y comenzar con este cliente.');}const objectives=draft.objectives.split('\\n').filter(t=>t.trim()).map((text,i)=>({id:state.agenda?.objectives[i]?.id||'objetivo-'+(i+1),text:text.trim(),priority:state.agenda?.objectives[i]?.priority||2}));const a={client,purpose:draft.purpose,context:draft.context,objectives};if(JSON.stringify(a)!==JSON.stringify(state.agenda))state=await api('agenda',a);await syncLiveContext();await check();if(!health?.brainReady||!(health.transcriptionReady??(health.diarize==='up')))throw Error('Comprueba que el asistente y la transcripción estén disponibles.');await beginMeetingCapture();elapsedMs=state.workflow.elapsedMs;startedAt=Date.now();running=true;await saveWorkflow({phase:'live'});show('live');notify('Reunión y grabación activas. El video se guarda en este navegador.');}catch(e){await window.copilotScreenRecorder?.stop().catch(()=>{});await window.copilotCapture.pause().catch(()=>{});running=false;notify(e.message);}finally{busy=false;$('cw-start').disabled=false;}}

async function pause(){if(busy)return;busy=true;try{if(running){try{await window.copilotScreenRecorder?.stop();}finally{await window.copilotCapture.pause();elapsedMs+=Date.now()-startedAt;startedAt=null;running=false;}await saveWorkflow();$('cw-pause').textContent='Reanudar';}else{try{await beginMeetingCapture();startedAt=Date.now();running=true;await saveWorkflow({phase:'live'});$('cw-pause').textContent='Pausar';}catch(error){await window.copilotScreenRecorder?.stop().catch(()=>{});await window.copilotCapture.pause().catch(()=>{});running=false;startedAt=null;throw error;}}}finally{busy=false;}}


async function end(){if(busy)return;busy=true;try{await window.copilotScreenRecorder?.stop();await window.copilotCapture.pause();if(running&&startedAt)elapsedMs+=Date.now()-startedAt;startedAt=null;running=false;await saveWorkflow({phase:'review'});await window.reviewPanel.selectCall('current');show('review');$('mr-review').click();notify('Captura cerrada. Revisando la pauta y transcripción disponibles.');}catch(e){notify(e.message);}finally{busy=false;}}

$('cw-start').onclick=start;$('cw-pause').onclick=()=>pause().catch(e=>notify(e.message));$('cw-end').onclick=end;$('cw-voice').onchange=async()=>{const policy=$('cw-voice').checked?'critical':'off';const r=await fetch('/audio-policy',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({policy})});if(!r.ok){$('cw-voice').checked=false;notify('No se pudo cambiar audio');}else window.copilotCapture.audio(policy);};

setInterval(()=>{const ms=elapsedMs+(running&&startedAt?Date.now()-startedAt:0);$('cw-timer').textContent=String(Math.floor(ms/60000)).padStart(2,'0')+':'+String(Math.floor(ms/1000)%60).padStart(2,'0');const capture=window.copilotCapture.status();if(!hasSuggestion)$('cw-current-advice').textContent=capture.microphone&&capture.call?'Escuchando la conversación. Los consejos aparecerán aquí.':'Inicia o reanuda la captura para recibir sugerencias.';$('cw-pause').textContent=running?'Pausar':'Reanudar';$('cw-capture-state').textContent='Audio · '+(capture.transcriptionFailed?'transcripción detenida; respaldo local':capture.microphone&&capture.call?'capturando':capture.microphone?'solo micrófono':capture.call?'solo llamada':'detenido');},500);

window.addEventListener('copilot-event',e=>{const d=e.detail;if(d.clientKey!==undefined){$('mr-client').value=d.clientKey;window.reviewPanel.selectCall('current').catch(e=>notify(e.message));}if(d.reset){hasSuggestion=false;suggestedReply='';$('cw-voice').checked=false;window.copilotCapture.audio('off');running=false;elapsedMs=0;startedAt=null;show('prepare');}if(d.advice||d.support){hasSuggestion=true;const c=d.support||{focus:d.advice};suggestedReply=c.objection||c.question||c.focus||c.warning||'';const primary=c.warning||c.question||c.objection||c.focus||'Escuchando la conversación';$('cw-current-advice').textContent=primary;$('cw-suggestion-kind').textContent=c.warning?'Atención':c.question?'Pregunta sugerida':c.objection?'Respuesta a objeción':'Sugerencia actual';$('cw-support-content').textContent=[c.focus,c.question,c.objection,c.warning].filter(t=>t&&t!==primary).join(' · ');}if(d.silent&&!d.advice){hasSuggestion=false;}if(d.memory){const host=$('cw-agreements');host.replaceChildren();const items=d.memory.agreements||[];if(!items.length)host.textContent='Todavía no hay acuerdos detectados.';for(const text of items){const p=document.createElement('p');p.textContent='Registrado en memoria: '+text;host.append(p);}}if(d.audioPolicy)$('cw-voice').checked=d.audioPolicy!=='off';});

async function openCatalog(){await window.reviewPanel.selectCall('current');state=window.reviewPanel.state();show('pautas');await window.reviewPanel.refreshCatalog?.();}

async function currentMeeting(){await window.reviewPanel.selectCall('current');state=window.reviewPanel.state();show(state.workflow.phase);} setInterval(()=>{if(running&&!busy)saveWorkflow().catch(e=>notify(e.message));},5000);

const guide=$('cw-guide');
if(typeof guide?.showModal==='function'){
  const key='nexus-echo-guide-completed';
  const steps=[
    ['Prepara la reunión','Indica el cliente, carga o escribe objetivos y prueba el micrófono.'],
    ['Acompaña la conversación','Comparte la pestaña de la llamada con su audio. Durante la reunión puedes ajustar la pauta, marcar avances y preparar tus respuestas.'],
    ['Revisa lo ocurrido','Termina la captura para revisar los objetivos y la evidencia. Descarga la grabación desde su panel.']
  ];
  let step=0;
  function renderGuide(){
    $('cw-guide-step').textContent='Paso '+(step+1)+' de '+steps.length;
    $('cw-guide-title').textContent=steps[step][0];
    $('cw-guide-text').textContent=steps[step][1];
    $('cw-guide-back').disabled=step===0;
    $('cw-guide-next').textContent=step===steps.length-1?'Empezar':'Continuar';
    $('cw-guide-next').focus();
  }
  function finishGuide(){
    try{localStorage.setItem(key,'1');}catch{}
    guide.close();
  }
  $('cw-guide-next').onclick=()=>{if(step===steps.length-1)finishGuide();else{step++;renderGuide();}};
  $('cw-guide-back').onclick=()=>{if(step>0){step--;renderGuide();}};
  $('cw-guide-skip').onclick=finishGuide;
  guide.addEventListener('cancel',e=>{e.preventDefault();finishGuide();});
  try{if(!localStorage.getItem(key)){guide.showModal();renderGuide();}}catch{}
}
window.copilotWorkflow={start,pause,end,show,openCatalog};show('prepare');window.reviewPanel.refresh();

})();

</script>`;



