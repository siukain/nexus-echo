import {createHash} from 'node:crypto';
import {execFileSync} from 'node:child_process';

// Read staged bytes, including files added with -f. Never print matched values.
const git=(...args)=>execFileSync('git',args,{maxBuffer:64*1024*1024});
const files=git('ls-files','--stage','-z').toString().split('\0').filter(Boolean);
if(!files.length) throw Error('Índice vacío. Prepara los archivos antes de revisarlos.');
const rules=[
 ['clave privada',/-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----/],
 ['token conocido',/\b(?:sk-(?:proj-|svcacct-|or-v1-)?[\w-]{22,}|gh[pousr]_[\w]{25,}|github_pat_[\w]{25,}|(?:AKIA|ASIA)[A-Z0-9]{16}|AIza[\w-]{32,}|xox[baprs]-[\w-]{12,}|npm_[a-zA-Z0-9]{30,}|hf_[\w]{25,}|glpat-[\w-]{20,}|eyJ[\w-]{8,}\.eyJ[\w-]+\.[\w-]+)/],
 ['autenticación literal',/\b(?:Bearer|Basic)\s+[\w+./=-]{16,}|[a-z]+:\/\/[^\s/@:]+:[^\s/@]+@|[?&](?:token|access_token|sig|api_key)=[\w+%./=-]{12,}/i],
 ['posible secreto',/(?:password|passwd|api[_-]?key|secret|access[_-]?token|auth[_-]?token|refresh[_-]?token|authorization)["']?\s*[:=]\s*["']([\w+./@=-]{12,})["']/i],
 ['ruta personal',/(?:[a-z]:[\\/]+Users[\\/]+(?!Public\b)|\/(?:home|Users)\/)[\w.-]+/i],
 ['contacto',/[\w.+-]+@(?:gmail|outlook|hotmail|icloud|protonmail|yahoo)\.com\b/i],
 ['registro privado',/https?:\/\/(?:hooks\.slack\.com\/services\/|discord(?:app)?\.com\/api\/webhooks\/)|_authToken\s*=\s*[\w-]+/i]
];
const rows=files.map(entry=>{
 const tab=entry.indexOf('\t'), [mode,id,stage]=entry.slice(0,tab).split(' ');
 return {file:entry.slice(tab+1),mode,id,stage};
});
const data=execFileSync('git',['cat-file','--batch'],{input:rows.map(r=>r.id+'\n').join(''),maxBuffer:128*1024*1024});
let pos=0, errors=0;
for(const {file,mode,stage} of rows){
 const end=data.indexOf(10,pos), size=Number(data.toString('ascii',pos,end).split(' ')[2]);
 if(!Number.isSafeInteger(size))throw Error('Objeto inválido');
 const bytes=data.subarray(end+1,end+1+size); pos=end+2+size;
 const report=label=>{console.error(JSON.stringify(file)+' — '+label);errors++};
 if(!/^100(644|755)$/.test(mode)||stage!=='0') report('tipo o conflicto');
 if(file.startsWith('desktop/'))report('prototipo anterior');
 if(file!=='.env.example' && /(?:^|\/)(?:\.env(?:\..*)?|\.npmrc|\.netrc|\.aws|\.ssh|\.codex|data|Pautas|profiles|recordings|logs|artifacts|target|node_modules|credentials[^/]*\.json|auth\.json|tokens?\.json|secrets?(?:\..*)?|id_(?:rsa|ed25519))(?:\/|$)|\.(?:pem|key|pfx|p12|db|sqlite\d*|log|zip|exe|dll|mp4|wav|pcm|har)$/i.test(file))report('archivo privado o generado');
 const reviewedIcon=file==='assets/NexusEcho.png' &&
   createHash('sha256').update(bytes).digest('hex')==='b1cb66456db226c54c8ded5cb7ae180478a95329f786f056083a2342f49ba3de';
 if(bytes.includes(0) && !reviewedIcon)report('binario sin revisar');
 const text=bytes.toString('utf8');
 if(file==='.env.example' && /^\s*(?:export\s+)?\w*(?:KEY|TOKEN|SECRET|PASSWORD)\s*=[ \t]*[^\s#]/im.test(text))report('valor en plantilla');
  const fixture={
  'src/voice/copilot-improvements.test.ts':'test-not-a-real-key',
  'src/voice/copilot-live.test.ts':'not-returned',
  'src/voice/copilot-settings.test.ts':'fictional-key-123'
 }[file];
 for(const [label,re] of rules){
   const input=label==='posible secreto' && fixture ? text.replaceAll("'"+fixture+"'","''").replaceAll('"'+fixture+'"','""') : text;
   if(re.test(input))report(label);
 }
}
console.log(rows.length+' archivos en el índice. Alertas: '+errors);
if(errors)process.exitCode=1;
