import {createHash} from 'node:crypto';
import {copyFileSync, mkdirSync, readFileSync, writeFileSync, readdirSync, statSync} from 'node:fs';
import {dirname, resolve, relative, join} from 'node:path';
import {fileURLToPath} from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const dest = resolve(root,process.argv[2] ?? 'artifacts/NexusEcho-EN-ES');
const files = {
  'Nexus-Echo-eficiente.cmd':'scripts/Nexus-Echo-eficiente.cmd',
  'nexus-echo.exe':'tmp/nexus-echo/target/release/nexus-echo.exe',
  'capture-worker.exe':'tmp/nexus-echo/target/release/capture-worker.exe',
  'server-bin/pilot.exe':'rust/app/target/release/pilot.exe',
  'codex-notices.exe':'rust/app/target/release/codex-notices.exe',
  'review-player.ps1':'tmp/nexus-echo/review-player.ps1',
  'src/integrations.mjs':'tmp/nexus-echo/src/integrations.mjs',
  'client_memory.mjs':'tmp/nexus-echo/client_memory.mjs',
  'client_memory_cli.mjs':'tmp/nexus-echo/client_memory_cli.mjs',
  'THIRD_PARTY_NOTICES.md':'THIRD_PARTY_NOTICES.md',
  'LEEME.md':'docs/copiloto-v2/ARRANQUE.md'
};
function digest(p) {return createHash('sha256').update(readFileSync(p)).digest('hex');}
if(!process.argv.includes('--verify')) {
  mkdirSync(dirname(dest), {recursive:true});
  mkdirSync(dest); // Never overwrite a previous version, profile, or another build.
  const sha256={};
  for(const [name,source] of Object.entries(files)) {
    const from=resolve(root,source),to=resolve(dest,name);
    if(!statSync(from).isFile()) throw Error('Falta '+source);
    mkdirSync(dirname(to),{recursive:true});
    copyFileSync(from,to);
    sha256[name]=digest(from);
  }
  writeFileSync(join(dest,'bundle.json'),JSON.stringify({schema:1,sha256},null,2));
}
const manifest=JSON.parse(readFileSync(join(dest,'bundle.json'),'utf8'));
if (manifest?.schema !== 1 || Object.keys(manifest).length !== 2 ||
    !manifest.sha256 || Object.keys(manifest.sha256).length !== Object.keys(files).length ||
    !Object.keys(files).every(name => Object.hasOwn(manifest.sha256, name))) {
  throw Error('El manifiesto no coincide con los recursos del piloto');
}
const approved=new Set([...Object.keys(files),'bundle.json']);
for (const entry of readdirSync(dest,{recursive:true,withFileTypes:true})) {
  const file=relative(dest,join(entry.parentPath,entry.name)).replaceAll('\\','/');
  if(entry.isDirectory() && ['server-bin','src'].includes(file)) continue;
  if(!entry.isFile() || !approved.delete(file)) throw Error('Recurso inesperado: '+file);
  if(file!=='bundle.json' && digest(join(dest,file))!==manifest.sha256[file]) throw Error('Hash incorrecto: '+file);
}
if(approved.size) throw Error('Faltan archivos: '+Array.from(approved));
console.log('Paquete validado.', Object.keys(files).length, 'archivos y manifiesto.');


