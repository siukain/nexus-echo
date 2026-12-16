import {test} from 'node:test';
import assert from 'node:assert/strict';
import {createRequire} from 'node:module';
import {mkdtempSync,mkdirSync,readFileSync,writeFileSync,rmSync} from 'node:fs';
import {join} from 'node:path';
import {tmpdir} from 'node:os';
import {pathToFileURL} from 'node:url';
import {spawnSync} from 'node:child_process';
import ts from 'typescript';
import {emptyMemory,parseSupport,parseAnalysis} from './copilot-companion.js';

test('permanent facade invokes native exports and ignores surplus public arguments',{skip:process.env.RUST_ANYTHING_MODE==='old'||process.env.RUST_ANYTHING_UNIT_COPILOT_COMPANION==='original'},()=>{
 const native=createRequire(import.meta.url)('../../rust/copilot-companion-rs/index.cjs');
 const original=native.emptyMemory;
 try{native.emptyMemory=()=>({...original(),summary:'native-facade-probe'});assert.equal(emptyMemory().summary,'native-facade-probe');}finally{native.emptyMemory=original;}
 assert.deepEqual((parseSupport as Function)('Consejo',123),parseSupport('Consejo'));
 assert.deepEqual((parseAnalysis as Function)('{"memory":{}}',123),parseAnalysis('{"memory":{}}'));
 const a=emptyMemory(),b=emptyMemory();a.needs.push('solo esta llamada');assert.deepEqual(b.needs,[]);
});

test('missing native binary fails explicitly; original implementation requires explicit rollback',()=>{
 const root=mkdtempSync(join(tmpdir(),'companion-missing-native-'));try{
  const dir=join(root,'src','voice');mkdirSync(dir,{recursive:true});writeFileSync(join(root,'package.json'),'{"type":"module"}');
  const source=readFileSync(new URL('./copilot-companion.ts',import.meta.url),'utf8');
  const file=join(dir,'copilot-companion.js');writeFileSync(file,ts.transpileModule(source,{compilerOptions:{target:ts.ScriptTarget.ES2022,module:ts.ModuleKind.ES2022}}).outputText);
  const script='const m=await import('+JSON.stringify(pathToFileURL(file).href)+');console.log(JSON.stringify(m.parseSupport("Consejo")))';
  const env={...process.env,RUST_ANYTHING_MODE:'new',RUST_ANYTHING_UNIT_COPILOT_COMPANION:''};
  const missing=spawnSync(process.execPath,['--input-type=module','-e',script],{env,encoding:'utf8',timeout:10000,windowsHide:true});assert.notEqual(missing.status,0);assert.match(missing.stderr,/npm run native:build/);
  const old=spawnSync(process.execPath,['--input-type=module','-e',script],{env:{...env,RUST_ANYTHING_MODE:'old'},encoding:'utf8',timeout:10000,windowsHide:true});assert.equal(old.status,0,old.stderr);assert.equal(JSON.parse(old.stdout).focus,'Consejo');
 }finally{rmSync(root,{recursive:true,force:true});}
});
