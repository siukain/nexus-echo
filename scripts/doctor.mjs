import 'dotenv/config';
import {spawnSync} from 'node:child_process';
import {existsSync,readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import bindingPath from '../rust/native-binding.cjs';
const brain=process.env.COPILOT_BRAIN||'codex',transcription=process.env.COPILOT_TRANSCRIPTION||'whisper';
console.log('Node:',process.versions.node,'| .env:',existsSync('.env')?'presente':'ausente');
console.log('Razonamiento:',brain,'| Transcripción:',transcription);
const modules=JSON.parse(readFileSync('rust/native-modules.json','utf8'));
const missing=modules.filter(name=>!existsSync(bindingPath(resolve('rust',name),name.replaceAll('-','_'))));
console.log('Bindings Rust:',modules.length-missing.length+'/'+modules.length+' presentes; plataforma '+process.platform+'/'+process.arch);
if(missing.length)console.log('Faltan: '+missing.join(', ')+'. Ejecuta npm run native:build.');
if(brain==='openai'||transcription==='realtime')console.log('OPENAI_API_KEY:',process.env.OPENAI_API_KEY?'configurada (no se muestra)':'FALTA');
if(brain==='codex'){const r=spawnSync(process.env.COPILOT_CODEX_BIN||'codex',['login','status'],{encoding:'utf8',timeout:6000,windowsHide:true});console.log('Codex login:',r.status===0?'disponible; verifica que sea ChatGPT':'no disponible; ejecuta codex login');}
for(const [name,url] of [['TTS',process.env.TTS_URL||'http://127.0.0.1:15002'],['Whisper',process.env.DIARIZE_URL||'http://127.0.0.1:15003']]){try{await fetch(url,{signal:AbortSignal.timeout(2000)});console.log(name+': servicio responde');}catch{console.log(name+': no responde'+(name==='TTS'?' (opcional si solo usas texto)':''));}}
console.log('Este diagnóstico no consume APIs ni valida inferencia/modelo.');
