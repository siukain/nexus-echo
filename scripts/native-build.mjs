import {createRequire} from 'node:module';
import {spawnSync} from 'node:child_process';
import {existsSync,mkdirSync,readFileSync,renameSync,rmSync,writeFileSync} from 'node:fs';
import {resolve,dirname,join} from 'node:path';
import {homedir,tmpdir} from 'node:os';
import {createHash,randomUUID} from 'node:crypto';
const modules=JSON.parse(readFileSync('rust/native-modules.json','utf8'));
const workspace=resolve('.');
const local=join(homedir(),'.cargo','bin',process.platform==='win32'?'cargo.exe':'cargo');
const cargo=process.env.CARGO||(existsSync(local)?local:'cargo');
// MSVC can reject long artifact paths. Isolate each checkout in a short build cache.
const target=process.env.CARGO_TARGET_DIR||join(tmpdir(),'nexus-echo-native',createHash('sha256').update(workspace).digest('hex').slice(0,12));
const env={...process.env,CARGO_TARGET_DIR:resolve(target)};
const pathKey=Object.keys(env).find(k=>k.toUpperCase()==='PATH')||'PATH';env[pathKey]=dirname(cargo)+(process.platform==='win32'?';':':')+(env[pathKey]||'');
// Each Linux addon otherwise brings its own rusty_alloc static TLS into Node.
// The only default feature of these crates is global-allocator.
const linux = process.platform === 'linux';
const loadAddon = createRequire(import.meta.url);
for(const name of modules){
const crate=resolve('rust',name);
const result=spawnSync(cargo,['build','--release','--locked',...(linux?['--no-default-features']:[]),'--manifest-path',join(crate,'Cargo.toml')],{stdio:'inherit',windowsHide:true,env});
if(result.status!==0){console.error('No se pudo compilar Rust. Instala la toolchain indicada en README y las herramientas nativas de tu plataforma.');process.exit(result.status??1);}
const base=name.replaceAll('-','_');
const library=process.platform==='win32'?base+'.dll':process.platform==='darwin'?'lib'+base+'.dylib':'lib'+base+'.so';
const binary=readFileSync(join(env.CARGO_TARGET_DIR,'release',library));
const digest=createHash('sha256').update(binary).digest('hex');
const directory=join(crate,'target','node',process.platform+'-'+process.arch);
mkdirSync(directory,{recursive:true});
const binding=join(directory,base+'-'+digest+'.node');
if(!existsSync(binding)) publish(binding,binary);
// Load all bindings together to catch dlopen failures before starting the suite.
if(linux) loadAddon(binding);
publish(join(directory,'current'),digest+'\n');
console.log(name+': binding listo para '+process.platform+'/'+process.arch+'.');
}

function publish(destination, contents) {
  const staging=destination+'.'+randomUUID()+'.tmp';
  try {
    writeFileSync(staging,contents,{flag:'wx'});
    try {
      renameSync(staging,destination);
    } catch (error) {
      if (!['EPERM','EACCES','EBUSY','EEXIST'].includes(error.code) ||
          !existsSync(destination) ||
          !readFileSync(destination).equals(Buffer.from(contents))) throw error;
    }
  } finally {
    rmSync(staging,{force:true});
  }
}
