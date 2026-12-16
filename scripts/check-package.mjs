import {readdirSync,readFileSync} from 'node:fs';
import {join,relative} from 'node:path';
const roots=['tmp/nexus-echo/src','tmp/nexus-echo/openscreen-eval','src','tests','services','scripts','docs','examples','.github','rust'];
const files=['tmp/nexus-echo/review-player.ps1','tmp/nexus-echo/client_memory.mjs','tmp/nexus-echo/client_memory_cli.mjs','tmp/nexus-echo/client_memory.test.mjs','tmp/nexus-echo/Cargo.toml','tmp/nexus-echo/Cargo.lock','package.json','package-lock.json','README.md','.env.example','.gitignore','.gitattributes','tsconfig.json','rust-toolchain.toml','THIRD_PARTY_NOTICES.md'];
function walk(dir){for(const e of readdirSync(dir,{withFileTypes:true})){const p=join(dir,e.name);if(e.isDirectory()){if(!['__pycache__','target','.rust-anything','pkg','package'].includes(e.name))walk(p);}else if(e.name!=='test-inputs.jsonl'&&!/\.(pyc|node|so|dll|pyd)$/.test(e.name))files.push(p);}}
for(const root of roots)walk(root);
const rules=[['private key',/-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----/],['API token',/\bsk-(?:proj-)?[A-Za-z0-9_-]{32,}/],['GitHub token',/\b(?:ghp_|github_pat_)[A-Za-z0-9_]{30,}/],['personal Windows path',/[A-Z]:[\\/]+Users[\\/]+(?!Public\b)[A-Za-z0-9_.-]+/i],['private contact',/[A-Za-z0-9_.+-]+@(?:gmail|hotmail|outlook)\.com/i]];
let errors=0;
for(const file of files){const text=readFileSync(file,'utf8');for(const [label,re] of rules)if(re.test(text)){console.error(file+': '+label);errors++;}}
if(errors)process.exit(1);
console.log(files.length+' archivos de distribución revisados: sin secretos ni rutas personales detectados. Se usa una lista explícita de carpetas; no incluye datos de ejecución.');



