import {navigation,navigationStyle,dashboardStyle,workspaceHeader,themeControlsScript,wasmWorkspace} from './copilot-navigation.js';
import { existsSync, readFileSync, writeFileSync, renameSync, unlinkSync } from 'node:fs';
import { join } from 'node:path';
import { randomUUID } from 'node:crypto';
import type { IncomingMessage, ServerResponse } from 'node:http';
import { liveRequestAllowed } from './copilot-live.js';

type Provider = 'openai' | 'openrouter';
const names: Record<Provider, string> = { openai: 'OPENAI_API_KEY', openrouter: 'OPENROUTER_API_KEY' };
type Values = Partial<Record<Provider, string>>;
const modelNames = {
  brain: 'COPILOT_BRAIN',
  transcriptionMode: 'COPILOT_TRANSCRIPTION', realtime: 'COPILOT_REALTIME_MODEL',
  live: 'COPILOT_LIVE_MODEL', whisperModel: 'WHISPER_MODEL_SIZE',
  whisperDevice: 'WHISPER_DEVICE', whisperCompute: 'WHISPER_COMPUTE_TYPE',
  whisperLanguage: 'WHISPER_LANGUAGE', kokoroVoice: 'TTS_VOICE',
  kokoroLanguage: 'TTS_LANGUAGE', kokoroSpeed: 'TTS_SPEED',
  openai: 'COPILOT_OPENAI_MODEL', openaiDeep: 'COPILOT_OPENAI_DEEP_MODEL',
  openrouter: 'COPILOT_OR_MODEL', openrouterDeep: 'COPILOT_OR_DEEP_MODEL',
  ollama: 'COPILOT_OLLAMA_MODEL', ollamaDeep: 'COPILOT_OLLAMA_DEEP_MODEL',
  codex: 'COPILOT_CODEX_MODEL', codexDeep: 'COPILOT_CODEX_DEEP_MODEL',
  claude: 'COPILOT_MODEL', claudeDeep: 'COPILOT_DEEP_MODEL',
} as const;
type ModelField = keyof typeof modelNames;
type ModelValues = Partial<Record<ModelField, string>>;
const modelDefaults: ModelValues = {brain:'codex',transcriptionMode:'whisper',realtime:'gpt-live-transcribe',live:'gpt-live-1.1',whisperModel:'small',whisperDevice:'cpu',whisperLanguage:'es',kokoroVoice:'em_alex',kokoroLanguage:'e',kokoroSpeed:'1.15',openai:'gpt-6.1-terra',openrouter:'google/gemini-3.5-flash',ollama:'qwen2.5:7b',claude:'claude-haiku-4-5',claudeDeep:'claude-sonnet-5'};
function validModel(value: string): boolean { return value.length <= 160 && /^[A-Za-z0-9][A-Za-z0-9_.:/-]*$/.test(value); }
function validSetting(field: string, value: string): boolean {
  switch (field) {
    case 'brain': return ['openai','openrouter','ollama','codex','cli'].includes(value);
    case 'transcriptionMode': return ['whisper','realtime'].includes(value);
    case 'whisperDevice': return ['cpu','cuda','auto'].includes(value);
    case 'kokoroSpeed': return /^\d+(?:\.\d{1,2})?$/.test(value) && Number(value) >= 0.5 && Number(value) <= 2;
    case 'kokoroLanguage': return /^[abefhijpz]$/.test(value);
    default: return validModel(value);
  }
}
function writeAtomic(path: string, value: unknown): void {
  const temporary = path + '.' + randomUUID() + '.tmp';
  try { writeFileSync(temporary, JSON.stringify(value), {mode:0o600, flag:'wx'}); renameSync(temporary, path); }
  finally { try { unlinkSync(temporary); } catch {} }
}
async function audioReady(base: string): Promise<boolean> {
  try {
    const response = await fetch(base.replace(/\/+$/, '') + '/health', {
      signal: AbortSignal.timeout(2500), redirect: 'error'
    });
    if (!response.ok) return false;
    const health = await response.json();
    return health?.status === 'ok';
  } catch {
    return false;
  }
}

export class CredentialSettings {
  private readonly initialKeys: Values = {openai:process.env.OPENAI_API_KEY,openrouter:process.env.OPENROUTER_API_KEY};
  private path: string;
  private modelPath: string;
  constructor(root: string) { this.path = join(root, '.env.credentials'); this.modelPath = join(root, '.env.models'); }
  private readModels(): ModelValues {
    if (!existsSync(this.modelPath)) return {};
    const value: unknown = JSON.parse(readFileSync(this.modelPath, 'utf8'));
    if (!value || typeof value !== 'object' || Array.isArray(value)) throw Error('Configuración de modelos inválida');
    const result: ModelValues = {};
    for (const field of Object.keys(modelNames) as ModelField[]) {
      const v = (value as Record<string, unknown>)[field];
      if (v !== undefined) { if (typeof v !== 'string' || !validSetting(field,v)) throw Error('Configuración de modelos inválida'); result[field] = v; }
    }
    return result;
  }
  private read(): Values {
    if (!existsSync(this.path)) return {};
    const value: unknown = JSON.parse(readFileSync(this.path, 'utf8'));
    if (!value || typeof value !== 'object' || Array.isArray(value)) throw Error('Archivo de credenciales inválido');
    const result: Values = {};
    for (const p of Object.keys(names) as Provider[]) {
      const v = (value as Record<string, unknown>)[p];
      if (v !== undefined) { if (typeof v !== 'string' || !valid(v)) throw Error('Archivo de credenciales inválido'); result[p] = v; }
    }
    return result;
  }
  load(): void {
    for (const [p, v] of Object.entries(this.read())) process.env[names[p as Provider]] = v;
    for (const [field, value] of Object.entries(this.readModels())) process.env[modelNames[field as ModelField]] = value;
  }
  async handle(req: IncomingMessage, res: ServerResponse, path: string, origin: string): Promise<boolean> {
    if (path !== '/settings' && path !== '/settings/credentials' && path !== '/settings/models' && path !== '/settings/audio-health' && path !== '/settings/catalog') return false;
    res.setHeader('Cache-Control', 'no-store'); res.setHeader('Referrer-Policy', 'no-referrer');
    res.setHeader('X-Content-Type-Options', 'nosniff');
    const send = (code: number, value: unknown) => { res.writeHead(code, {'Content-Type':'application/json; charset=utf-8'}); res.end(JSON.stringify(value)); };
    if (!liveRequestAllowed(req, origin)) { send(403, {error:'Solo localhost y mismo origen.'}); return true; }
    if (path === '/settings' && req.method === 'GET') {
      const scripts = wasmWorkspace ? "'unsafe-inline' 'self' 'wasm-unsafe-eval'" : "'unsafe-inline'";
      res.setHeader('Content-Security-Policy', `default-src 'none'; script-src ${scripts}; style-src 'unsafe-inline'; connect-src 'self'; form-action 'none'; base-uri 'none'; frame-ancestors 'none'`);
      res.writeHead(200, {'Content-Type':'text/html; charset=utf-8'}); res.end(page); return true;
    }
    if (path === '/settings/catalog') {
      if (req.method !== 'GET') { send(405,{error:'Método inválido'}); return true; }
      const provider = new URL(req.url ?? '/', origin).searchParams.get('provider');
      if (provider === 'ollama') {
        try {
          const base = (process.env.OLLAMA_BASE_URL ?? 'http://localhost:11434').replace(/\/+$/, '');
          const response = await fetch(base + '/api/tags', {signal:AbortSignal.timeout(2500),redirect:'error'});
          if (!response.ok) throw Error();
          const {models} = await response.json();
          if (!Array.isArray(models)) throw Error();
          const ids = models.map(item => item?.model ?? item?.name)
            .filter((name): name is string => typeof name === 'string' && validModel(name));
          send(200,{models:[...new Set(ids)].sort()});
        } catch { send(502,{error:'No se pudo contactar a Ollama.'}); }
        return true;
      }
      if (provider !== 'openai' && provider !== 'openrouter') { send(400,{error:'Proveedor inválido'}); return true; }
      try {
        const key = this.read()[provider] ?? this.initialKeys[provider];
        if (!key) { send(200,{models:[]}); return true; }
        const endpoint = provider === 'openai' ? 'https://api.openai.com/v1/models' : 'https://openrouter.ai/api/v1/models/user';
        const result = await fetch(endpoint,{headers:{Authorization:'Bearer '+key},redirect:'error',signal:AbortSignal.timeout(8000)});
        if (!result.ok) throw Error();
        const {data} = await result.json();
        if (!Array.isArray(data)) throw Error();
        const models = data.flatMap(item => typeof item?.id === 'string' && validModel(item.id)
          ? [item.id] : []);
        send(200,{models:[...new Set(models)].sort()});
      } catch { send(502,{error:'No se pudo consultar el catálogo. Revisa la clave o ingresa un modelo manualmente.'}); }
      return true;
    }
    if (path === '/settings/audio-health') {
      if (req.method !== 'GET') { send(405,{error:'Método inválido'}); return true; }
      const [whisper, kokoro] = await Promise.all([
        audioReady(process.env.DIARIZE_URL ?? 'http://localhost:15003'),
        audioReady(process.env.TTS_URL ?? 'http://localhost:15002')
      ]);
      send(200, {whisper, kokoro});
      return true;
    }
    if (path === '/settings/models') {
      try {
        if (req.method === 'GET') {
          const values = this.readModels();
          send(200, Object.fromEntries((Object.keys(modelNames) as ModelField[]).map(field => [field, {
            saved: values[field] ?? null,
            active: process.env[modelNames[field]] || (field === 'openaiDeep' ? process.env.COPILOT_OPENAI_MODEL || modelDefaults.openai : field === 'codexDeep' ? process.env.COPILOT_CODEX_MODEL : modelDefaults[field]) || null
          }]))); return true;
        }
        if (req.method !== 'POST' || !/^application\/json(?:\s*;|$)/i.test(req.headers['content-type'] ?? '')) { send(405,{error:'Método o contenido inválido'}); return true; }
        let raw = ''; for await (const chunk of req) { raw += chunk; if (Buffer.byteLength(raw) > 4096) throw Error(); }
        const body: unknown = JSON.parse(raw);
        if (!body || typeof body !== 'object' || Array.isArray(body)) throw Error();
        const b = body as Record<string, unknown>;
        const changes = Object.keys(b).length === 1 && Object.hasOwn(b,'changes')
          ? b.changes : Object.keys(b).every(k => ['field','value'].includes(k)) && typeof b.field === 'string'
            ? {[b.field]:b.value} : null;
        if (!changes || typeof changes !== 'object' || Array.isArray(changes)) throw Error();
        const values = this.readModels();
        for (const [field,value] of Object.entries(changes)) {
          if (!Object.hasOwn(modelNames,field) || !(value === null || typeof value === 'string' && validSetting(field,value))) throw Error();
          if (value === null) delete values[field as ModelField]; else values[field as ModelField] = value;
        }
        writeAtomic(this.modelPath, values); send(200,{ok:true,restartRequired:true});
      } catch { send(400,{error:'No se pudo guardar el modelo. Revisa el identificador y los permisos.'}); }
      return true;
    }
    try {
      if (req.method === 'GET') {
        const values = this.read();
        send(200, Object.fromEntries((Object.keys(names) as Provider[]).map(p => [p, {saved: !!values[p], external: !!this.initialKeys[p], active: !!process.env[names[p]]}]))); return true;
      }
      if (req.method !== 'POST' || !/^application\/json(?:\s*;|$)/i.test(req.headers['content-type'] ?? '')) { send(405,{error:'Método o contenido inválido'}); return true; }
      let raw = ''; for await (const chunk of req) { raw += chunk; if (Buffer.byteLength(raw) > 4096) throw Error(); }
      const body: unknown = JSON.parse(raw);
      if (!body || typeof body !== 'object' || Array.isArray(body)) throw Error();
      const b = body as Record<string, unknown>;
      if (Object.keys(b).some(k => !['provider','value'].includes(k)) || (b.provider !== 'openai' && b.provider !== 'openrouter') || !(b.value === null || typeof b.value === 'string' && valid(b.value))) throw Error();
      const provider = b.provider as Provider;
      const values = this.read();
      if (b.value === null) delete values[provider]; else values[provider] = b.value as string;
      writeAtomic(this.path, values);
      send(200, {ok:true, restartRequired:true});
    } catch { send(400, {error:'No se pudo guardar. Revisa la entrada y los permisos del archivo local.'}); }
    return true;
  }
}
function audioPort(base: string | undefined, fallback: number): number {
  if (!base) return fallback;
  try { const url = new URL(base); return Number(url.port || (url.protocol === 'https:' ? 443 : 80)); }
  catch { return fallback; }
}
function valid(value: string): boolean { return value.length > 0 && value.length <= 2048 && /^[\x21-\x7e]+$/.test(value); }
const page = `<!doctype html>
<html lang="es"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Configuración · Nexus Echo</title>
<style>
:root{color:#142735;background:#f7f8f5;font:16px/1.45 system-ui,sans-serif;--line:#dce4df;--accent:#087a69}
*{box-sizing:border-box}body{margin:0;display:grid;grid-template-columns:190px minmax(0,1fr);min-height:100vh} [hidden]{display:none!important}
nav{background:#112632;color:white;padding:28px 16px}nav strong{display:block;font-size:20px;margin:0 8px 24px}nav a{display:block;color:#e7f1ee;text-decoration:none;padding:10px 12px;border-radius:8px;margin-bottom:5px}nav [aria-current]{background:var(--accent);font-weight:650}
h1{font-size:clamp(25px,3vw,37px);line-height:1.15;margin:0 0 22px}h2{font-size:22px;margin:0 0 8px}p{margin:8px 0}a{color:var(--accent)}
.row{display:grid;grid-template-columns:minmax(140px,1fr) minmax(0,1.35fr);gap:14px;align-items:center;padding:9px 0;border-bottom:1px solid var(--line)}
.row label{font-weight:600}.row input,.row select{width:100%;min-width:0}input,select,button{font:inherit;padding:7px 10px;border:1px solid #b9c9c2;border-radius:7px;background:white;color:inherit}button{cursor:pointer}button:disabled{opacity:.6;cursor:wait}
:focus-visible{outline:3px solid var(--accent);outline-offset:2px}.primary{background:var(--accent);border-color:var(--accent);color:white;font-weight:650}
.actions{display:flex;align-items:center;gap:10px;flex-wrap:wrap}.footer{justify-content:flex-end;margin-top:12px}
.provider{border-bottom:1px solid var(--line);padding:8px 0}.provider-head{display:grid;grid-template-columns:1fr 1fr auto;align-items:center;gap:10px}.provider input{max-width:320px}.provider details{padding-top:8px}
small,.note{color:#51645d}.badge{font-size:14px}.badge[data-state=ready]{color:#176839;font-weight:650}.badge[data-state=ready]::before{content:'● ';}.badge[data-state=down]{color:#992d29}
.service{grid-template-columns:1fr 1fr auto}.service code{color:#51645d}
summary{cursor:pointer;font-weight:650;color:var(--accent);margin:12px 0 3px}
@media(max-width:900px){body{grid-template-columns:78px minmax(0,1fr)}}
@media(max-width:520px){body{display:block}main{padding-top:18px}}
@media(max-width:430px){.row:not(.service){grid-template-columns:1fr;gap:5px}.service{grid-template-columns:1fr auto}.service code{grid-column:1/-1}.card{padding:14px}.provider-head{grid-template-columns:1fr auto}.provider-head .badge{grid-row:2}}
</style>
${navigationStyle}
${dashboardStyle}
${navigation("settings")}
<main class="settings-workspace workspace-frame">
${workspaceHeader("Configuración",true)}
<h1 class="workspace-title">Configuración del copiloto</h1>
<section class="card" aria-labelledby="providers-title"><h2 id="providers-title">Proveedores</h2>
<div class="provider">
  <details id="ollama-setup">
    <summary>Ollama local · Configurar</summary>
    <ol>
      <li><a href="https://ollama.com/download/windows" target="_blank" rel="noopener noreferrer">Instala Ollama para Windows</a> y abre la aplicación.</li>
      <li>Descarga un modelo si aún no tienes uno. Por ejemplo, ejecuta <code>ollama pull llama3.2:3b</code> en una terminal.</li>
      <li>Comprueba la conexión y selecciona Ollama para elegir tus modelos de consejo y análisis.</li>
    </ol>
    <div class="actions">
      <button type="button" id="ollama-check" disabled>Comprobar conexión</button>
      <button type="button" id="ollama-use" disabled>Elegir modelos de Ollama</button>
    </div>
  </details>
  <p id="ollama-catalog" class="note" role="status">Por comprobar</p>
</div>
<div id="providers"></div></section>
<form class="card" id="model-form" aria-labelledby="models-title">
<h2 id="models-title">Modelos por tarea</h2>
<div id="models"></div>
<details id="advanced"><summary>Ajustes avanzados</summary><div id="audio-models"></div></details>
<div class="actions footer"><button type="button" id="reset-model" hidden>Restablecer campo</button><button class="primary" id="save-models" disabled>Guardar cambios</button></div>
<p id="message" class="note" role="status"></p>
</form>
<section class="card" aria-labelledby="services-title"><h2 id="services-title">Servicios locales</h2>
<div id="audio-status" role="status">
<div class="row service"><strong>Whisper</strong><span class="badge" id="whisper-status">Por comprobar</span><code>Puerto ${audioPort(process.env.DIARIZE_URL, 15003)}</code></div>
<div class="row service"><strong>Kokoro</strong><span class="badge" id="kokoro-status">Por comprobar</span><code>Puerto ${audioPort(process.env.TTS_URL, 15002)}</code></div>
</div>
<div class="actions footer"><span id="installation-links"></span><button type="button" id="test-audio">Probar Whisper y Kokoro</button></div>
</section>
</main>
<script>
${themeControlsScript}
const catalogs={};
function providerFor(field){
  if(field==='ollama'||field==='ollamaDeep')return 'ollama';
  if(['openai','openaiDeep','live','realtime'].includes(field))return 'openai';
  if(field==='openrouter'||field==='openrouterDeep')return 'openrouter';
}
function matchesTask(id,model){
  if(id==='live')return /^gpt-live(?:$|-[0-9])/.test(model);
  if(id==='realtime')return /^gpt-live-transcribe(?:$|-)/.test(model);
  if(id==='openai'||id==='openaiDeep')return /^(gpt-|o[134])/.test(model)&&!/(audio|transcrib|realtime|live|image|tts|whisper|search|moderation)/.test(model);
  return true;
}
function fillChoices(id,list,examples){
  const available=(catalogs[providerFor(id)]||[]).filter(model=>matchesTask(id,model));
  list.replaceChildren();
  for(const model of new Set([...available,...examples.split('|').filter(Boolean)])){
    const option=document.createElement('option');option.value=model;list.append(option);
  }
}
async function loadCatalog(id,status){
  status.textContent='Consultando modelos…';
  try{
    const response=await fetch('/settings/catalog?provider='+id,{cache:'no-store'});
    if(!response.ok)throw Error();
    catalogs[id]=(await response.json()).models;
    status.textContent=catalogs[id].length?'Catálogo cargado. Elige modelos en los campos de abajo.':'El proveedor no devolvió modelos. Puedes escribir el identificador.';
  }catch{delete catalogs[id];status.textContent='Catálogo no disponible. Revisa la clave o escribe el identificador.';}
  for(const [field,,examples] of [...fields,...audioFields]){
    const list=document.getElementById('examples-'+field);
    if(list&&providerFor(field)===id)fillChoices(field,list,examples);
  }
}
const box=document.getElementById('providers'), message=document.getElementById('message');
async function refresh(){
  const response=await fetch('/settings/credentials');
  if(!response.ok)throw Error();
  const data=await response.json();
  box.replaceChildren();
  for(const [id,label] of [['openai','OpenAI'],['openrouter','OpenRouter']]){
    const connected=data[id].saved||data[id].external;
    const panel=document.createElement('div');
    panel.className='provider';
    const header=document.createElement('div');
    header.className='provider-head';
    const title=document.createElement('strong');
    title.textContent=label;
    const badge=document.createElement('span');
    badge.className='badge';
    badge.textContent=connected?'Clave configurada':'Sin conectar';
    badge.dataset.state=connected?'ready':'idle';
    const toggle=document.createElement('button');
    toggle.textContent=connected?'Administrar':'Conectar';
    const controls=document.createElement('div');
    controls.hidden=true;
    controls.className='actions';
    const input=document.createElement('input');
    input.type='password';
    input.autocomplete='off';
    input.placeholder='Clave de API';
    input.setAttribute('aria-label','Clave de '+label);
    toggle.onclick=()=>{controls.hidden=!controls.hidden;toggle.setAttribute('aria-expanded',String(!controls.hidden));if(!controls.hidden)input.focus();};
    toggle.setAttribute('aria-expanded','false');
    const save=document.createElement('button');
    save.textContent='Guardar clave';
    const remove=document.createElement('button');
    remove.textContent='Eliminar clave';
    remove.hidden=!data[id].saved;
    const catalog=document.createElement('p');
    catalog.className='note';
    catalog.setAttribute('role','status');
    async function change(value){
      save.disabled=remove.disabled=true;
      try{
        await post('/settings/credentials',{provider:id,value});
        await refresh();
        message.textContent='Reinicia el copiloto para aplicar el cambio de clave.';
      }catch{catalog.textContent='No se pudo guardar la clave.';}
      finally{input.value='';save.disabled=remove.disabled=false;}
    }
    save.onclick=()=>change(input.value);
    remove.onclick=()=>change(null);
    header.append(title,badge,toggle);
    controls.append(input,save,remove);
    panel.append(header,controls,catalog);
    box.append(panel);
    if(connected)void loadCatalog(id,catalog);
    else {
      delete catalogs[id];
      for(const [field,,examples] of [...fields,...audioFields]){
        const list=document.getElementById('examples-'+field);
        if(list&&providerFor(field)===id)fillChoices(field,list,examples);
      }
    }
  }
}
const fields=[['openai','OpenAI: consejo','gpt-6.1-terra|gpt-6-luna'],['openaiDeep','OpenAI: análisis profundo','gpt-6.1-terra|gpt-6-luna'],['openrouter','OpenRouter: consejo','openrouter/auto'],['openrouterDeep','OpenRouter: análisis profundo','openrouter/auto'],['ollama','Ollama: consejo','qwen2.5:7b|llama3.2:3b|qwen3:4b|gemma3:4b'],['ollamaDeep','Ollama: análisis profundo','qwen2.5:7b|llama3.2:3b|qwen3:4b|gemma3:4b'],['codex','Codex: consejo',''],['codexDeep','Codex: análisis profundo',''],['claude','Claude CLI: consejo',''],['claudeDeep','Claude CLI: análisis profundo','']];
const audioFields=[
 ['transcriptionMode','Modo de transcripción al iniciar','whisper|realtime'],
 ['realtime','Modelo de transcripción Realtime','gpt-live-transcribe'],
 ['live','Modelo conversacional de Live Lab','gpt-live-1.1'],
 ['whisperModel','Whisper · Modelo','tiny|base|small|medium|large-v3|turbo'],
 ['whisperDevice','Whisper · Dispositivo','cpu|cuda|auto'],
 ['whisperCompute','Whisper · Precisión','int8|float16|float32|auto'],
 ['whisperLanguage','Whisper · Idioma','es|en|pt'],
 ['kokoroVoice','Kokoro · Voz','em_alex|ef_dora|em_santa'],
 ['kokoroLanguage','Kokoro · Código de idioma','e|a|b|p|f|h|i|j|z'],
 ['kokoroSpeed','Kokoro · Velocidad (0.5 a 2)','1|1.15|1.25']
];
function installationLink(service) {
  const link=document.createElement('a');
  link.href=service==='whisper'
    ? 'https://github.com/SYSTRAN/faster-whisper/tree/v1.2.1#installation'
    : 'https://pypi.org/project/kokoro/0.9.4/';
  link.textContent=service==='whisper'?'Instalar Whisper local':'Instalar Kokoro local';
  link.target='_blank';
  link.rel='noopener noreferrer';
  return link;
}
const brains={
  openai:['OpenAI','openai','openaiDeep'],
  openrouter:['OpenRouter','openrouter','openrouterDeep'],
  ollama:['Ollama local','ollama','ollamaDeep'],
  codex:['Codex','codex','codexDeep'],
  cli:['Claude CLI','claude','claudeDeep']
};
const form=document.getElementById('model-form');
const saveModels=document.getElementById('save-models');
const resetModel=document.getElementById('reset-model');
let baseline={}, changes={}, selectedField=null;
let ollamaController;
function refreshOllama(checkOnly=false){
  ollamaController?.abort();
  const status=document.getElementById('ollama-catalog');
  const brain=document.getElementById('setting-brain');
  if(brain.value!=='ollama'&&!checkOnly){if(status.textContent==='Buscando modelos instalados en Ollama…')status.textContent='Por comprobar';return;}
  const controller=new AbortController();
  ollamaController=controller;
  status.textContent='Buscando modelos instalados en Ollama…';
  void (async()=>{
    let models=[];
    try{
      const response=await fetch('/settings/catalog?provider=ollama',{cache:'no-store',signal:controller.signal});
      if(!response.ok)throw Error();
      models=(await response.json()).models;
      if(controller.signal.aborted)return;
      status.textContent=models.length?'Ollama disponible. Modelos instalados: '+models.length+'.':'Ollama no tiene modelos instalados.';
    }catch{
      if(controller.signal.aborted)return;
      status.textContent='Ollama no responde. Comprueba que esté iniciado; puedes escribir un modelo manualmente.';
    }
    for(const id of ['ollama','ollamaDeep']){
      const input=document.getElementById('setting-'+id);
      const chooser=document.getElementById('installed-'+id);
      chooser.replaceChildren(new Option('Elegir modelo instalado…',''));
      for(const model of models)chooser.add(new Option(model,model));
      chooser.hidden=!models.length;
      chooser.value=models.includes(input.value)?input.value:'';
      input.hidden=!!models.length;
      if(models.length){
        chooser.add(new Option('Ingresar otro modelo…',''));
        chooser.options[chooser.options.length-1].dataset.manual='true';
        if(input.value&&!models.includes(input.value)){
          chooser.add(new Option(input.value,input.value));
          chooser.value=input.value;
        }
      }
    }
  })();
}
async function post(path,body){
  const response=await fetch(path,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
  if(!response.ok)throw Error();
}
function record(id,value){
  if((value===null&&baseline[id].saved===null) || value===(baseline[id].saved??baseline[id].active??''))delete changes[id];
  else changes[id]=value;
  saveModels.disabled=!Object.keys(changes).length;
}
async function refreshModels(){
  const response=await fetch('/settings/models',{cache:'no-store'});
  if(!response.ok)throw Error();
  baseline=await response.json();
  changes={};
  selectedField=null;
  resetModel.hidden=true;
  saveModels.disabled=true;
  const root=document.getElementById('models');
  const advanced=document.getElementById('audio-models');
  root.replaceChildren();
  advanced.replaceChildren();
  const rows={};
  function control(id,label,examples,options){
    const row=document.createElement('div');
    row.className='row';
    const caption=document.createElement('label');
    caption.htmlFor='setting-'+id;
    caption.textContent=label;
    const input=document.createElement(options?'select':'input');
    input.id=caption.htmlFor;
    if(options){
      for(const [value,name] of options){
        const option=document.createElement('option');option.value=value;option.textContent=name;input.append(option);
      }
    }else{
      const list=document.createElement('datalist');
      list.id='examples-'+id;
      input.setAttribute('list',list.id);
      input.placeholder='Predeterminado';
      fillChoices(id,list,examples);
      row.append(list);
    }
    input.value=baseline[id].saved??baseline[id].active??'';
    input.oninput=()=>{record(id,input.value.trim()||null);selectField();syncRows();if(id==='brain')refreshOllama();};
    function selectField(){
      selectedField={id,input};
      resetModel.hidden=baseline[id].saved===null && !Object.hasOwn(changes,id);
    }
    input.onfocus=selectField;
    if(id==='ollama'||id==='ollamaDeep'){
      const controls=document.createElement('div');
      const chooser=document.createElement('select');
      chooser.id='installed-'+id;
      chooser.setAttribute('aria-label',label+' · modelos instalados');
      chooser.hidden=true;
      chooser.onfocus=selectField;
      chooser.onchange=()=>{
        if(chooser.selectedOptions[0]?.dataset.manual){input.hidden=false;input.focus();return;}
        if(!chooser.value)return;
        input.value=chooser.value;
        input.hidden=true;
        input.oninput();
      };
      controls.append(chooser,input);
      row.append(caption,controls);
    }else row.append(caption,input);
    rows[id]=row;
    return row;
  }
  root.append(control('brain','Proveedor de razonamiento','',Object.entries(brains).map(([id,entry])=>[id,entry[0]])));

  for(const [id,label,examples] of fields)
    root.append(control(id,label.endsWith(': consejo')?'Consejo en vivo':'Análisis profundo',examples));
  for(const [id,label,examples] of audioFields){
    if(id==='transcriptionMode')root.append(control(id,'Transcripción','',[['whisper','Whisper local'],['realtime','OpenAI Realtime']]));
    else if(id==='kokoroVoice')root.append(control(id,'Voz local del copiloto',examples));
    else if(id==='live')root.append(control(id,'Conversación Live Lab',examples));
    else if(id==='realtime')root.append(control(id,'Modelo de transcripción Realtime',examples));
    else advanced.append(control(id,label,examples));
  }
  function syncRows(){
    const brain=document.getElementById('setting-brain').value;
    const active=brains[brain]||brains.codex;
    for(const [id] of fields)rows[id].hidden=!active.slice(1).includes(id);
    rows.realtime.hidden=document.getElementById('setting-transcriptionMode').value!=='realtime';
  }
  resetModel.onclick=()=>{
    if(!selectedField)return;
    const {id,input}=selectedField;
    input.value=baseline[id].active??'';
    record(id,null);
    syncRows();
    if(id==='brain'||id.startsWith('ollama'))refreshOllama();
  };
  syncRows();
  refreshOllama();
  const check=document.getElementById('ollama-check');
  const use=document.getElementById('ollama-use');
  check.disabled=use.disabled=false;
  check.onclick=()=>refreshOllama(true);
  use.onclick=()=>{
    const selector=document.getElementById('setting-brain');
    const changed=selector.value!=='ollama';
    selector.value='ollama';
    if(changed)selector.oninput();else refreshOllama();
    document.getElementById('installed-ollama').hidden
      ? document.getElementById('setting-ollama').focus()
      : document.getElementById('installed-ollama').focus();
    message.textContent='Elige los modelos y pulsa Guardar cambios.';
  };
}
form.onsubmit=async e=>{
  e.preventDefault();
  if(saveModels.disabled)return;
  const snapshot={...changes};
  saveModels.disabled=true;
  for(const input of form.querySelectorAll('input,select'))input.disabled=true;
  resetModel.disabled=true;
  try{
    await post('/settings/models',{changes:snapshot});
    await refreshModels();
    message.textContent='Cambios guardados. Reinicia el copiloto o el servicio local que modificaste.';
  }catch{
    message.textContent='Revisa los valores. No se guardaron los cambios.';
    saveModels.disabled=false;
  }finally{
    for(const input of form.querySelectorAll('input,select'))input.disabled=false;
    resetModel.disabled=false;
  }
};
const links=document.getElementById('installation-links');
links.className='actions';
links.append(installationLink('whisper'),installationLink('kokoro'));
const testAudio=document.getElementById('test-audio');
async function testServices(){
  const statuses=[['whisper','Whisper'],['kokoro','Kokoro']];
  const show=value=>{for(const [id,label] of statuses){const badge=document.getElementById(id+'-status');badge.textContent=value(id);badge.dataset.state=badge.textContent==='Disponible'?'ready':badge.textContent==='No disponible'?'down':'idle';}};
  testAudio.disabled=true;
  show(()=> 'comprobando…');
  try{
    const response=await fetch('/settings/audio-health',{cache:'no-store'});
    if(!response.ok)throw Error();
    const result=await response.json();
    show(id=>result[id]===true?'Disponible':'No disponible');
  }catch{show(()=> 'no se pudo comprobar');}
  finally{testAudio.disabled=false;}
};
testAudio.onclick=testServices;
void testServices();
Promise.all([refresh(),refreshModels()]).catch(()=>message.textContent='No se pudo cargar la configuración.');</script></html>`;
