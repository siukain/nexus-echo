import {readFileSync,existsSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {resolve,join,dirname} from 'node:path';
import {homedir,tmpdir} from 'node:os';
import {createHash} from 'node:crypto';
const modules=JSON.parse(readFileSync('rust/native-modules.json','utf8'));
const local=join(homedir(),'.cargo','bin',process.platform==='win32'?'cargo.exe':'cargo');
const cargo=process.env.CARGO||(existsSync(local)?local:'cargo');
const env={...process.env,CARGO_TARGET_DIR:process.env.CARGO_TARGET_DIR||join(tmpdir(),'nexus-echo-native',createHash('sha256').update(resolve('.')).digest('hex').slice(0,12))};
const pathKey=Object.keys(env).find(k=>k.toUpperCase()==='PATH')||'PATH';env[pathKey]=dirname(cargo)+(process.platform==='win32'?';':':')+(env[pathKey]||'');
let failures=0;
for(const name of modules){
 const crate=join('rust',name);console.log('\nVerificando '+name);
 const commands=[
  [cargo,['fmt','--manifest-path',join(crate,'Cargo.toml'),'--','--check']],
  [cargo,['clippy','--locked','--all-targets','--manifest-path',join(crate,'Cargo.toml'),'--','-D','warnings']],
  [cargo,['test','--locked','--manifest-path',join(crate,'Cargo.toml')]]
 ];
 for(const [bin,args] of commands){const result=spawnSync(bin,args,{stdio:'inherit',windowsHide:true,env});if(result.status!==0){failures++;console.error(name+': verificación fallida');}}
}
if(failures)process.exit(1);
console.log('\n'+modules.length+' módulos nativos verificados.');
