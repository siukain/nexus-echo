import { test } from 'node:test';
import { strict as assert } from 'node:assert';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { ClientMemory } from './client_memory.mjs';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

test('aislamiento, reinicio, vigencia, corrección y borrado', () => {
  const dir = mkdtempSync(join(tmpdir(), 'memory-')); const path = join(dir, 'memory.db');
  try {
    let m = new ClientMemory(path);
    m.client('1', 'Ana'); m.client('2', 'Ana'); m.session('s1', 'one.json'); m.session('s2', 'two.json');
    m.link('s1', '1'); m.link('s2', '2');
    const f = {id:'f1', client:'1', session:'s1', evidence:'segmento 1', text:'original', validated:true};
    m.save(f); m.save({...f,id:'f2',client:'2',session:'s2',text:'otro'});
    m.save({...f,id:'expired',validUntil:'2020-01-01'}); m.save({...f,id:'unvalidated',validated:false});
    m.correct('f1','corregido'); m.save({...f,text:'regenerado'}); m.close();
    m = new ClientMemory(path);
    assert.deepEqual(m.context('1','2026-12-15').map(x=>x.text), ['corregido']);
    assert.deepEqual(m.context('2','2026-12-15').map(x=>x.text), ['otro']);
    m.remove('f1'); m.save(f); assert.equal(m.context('1','2026-12-15').length,0);
    m.unlink('s2'); assert.equal(m.db.prepare('SELECT manifest FROM sessions WHERE id=?').get('s2').manifest,'two.json');
    assert.equal(m.context('2','2026-12-15').length,0);
    m.link('s2','1'); assert.equal(m.context('2','2026-12-15').length,0);
    m.save({...f,id:'f2',client:'1',session:'s2',text:'intentó mover'});
    assert.equal(m.db.prepare('SELECT client_id FROM facts WHERE id=?').get('f2').client_id,'2');
    assert.throws(()=>m.link('s2','inexistente')); m.close();
  } finally { rmSync(dir,{recursive:true,force:true}); }
});

test('puente crea ficha, vincula y guarda intervención validada', () => {
  const dir = mkdtempSync(join(tmpdir(), 'memory-cli-')); const db = join(dir, 'db.sqlite');
  const run = payload => spawnSync(process.execPath, [fileURLToPath(new URL('./client_memory_cli.mjs', import.meta.url))], {input:JSON.stringify({db,...payload}), encoding:'utf8'});
  try {
    const created = run({action:'create',name:'Ana'}); assert.equal(created.status,0,created.stderr);
    const clientId = JSON.parse(created.stdout)[0].id;
    assert.equal(run({action:'save',callId:'call',evidence:'s1',text:'Confirmado'}).status,1);
    assert.equal(run({action:'prepare',callId:'call',clientId}).status,0);
    assert.equal(run({action:'save',callId:'call',evidence:'s1',text:'Confirmado'}).status,0);
    const linked = JSON.parse(run({action:'linked',callId:'call'}).stdout);
    const workspace = () => JSON.parse(run({action:'workspace'}).stdout)[0];
    assert.deepEqual(workspace().sessions,['call']);
    const [fact] = workspace().facts;
    assert.equal(fact.text,'Confirmado');
    assert.equal(run({action:'exclude',callId:'call',id:fact.id}).status,0);
    assert.deepEqual(workspace().facts,[]);
    assert.equal(run({action:'include',callId:'call',id:fact.id}).status,0);
    assert.equal(linked.client.name,'Ana');
    assert.deepEqual(linked.facts.map(f=>f.text),['Confirmado']);
    assert.equal(JSON.parse(run({action:'linked',callId:'missing'}).stdout),null);
    const memory = new ClientMemory(db);
    assert.equal(memory.context(clientId,'2026-12-15')[0].text,'Confirmado'); memory.close();
  } finally { rmSync(dir,{recursive:true,force:true}); }
});

test('exclusión y acciones del puente respetan el cliente vinculado', () => {
  const dir = mkdtempSync(join(tmpdir(), 'memory-scope-')); const db = join(dir, 'db.sqlite');
  const run = payload => spawnSync(process.execPath, [fileURLToPath(new URL('./client_memory_cli.mjs', import.meta.url))], {input:JSON.stringify({db,...payload}), encoding:'utf8'});
  try {
    const m = new ClientMemory(db); m.client('a','Ana'); m.client('b','Ana'); m.session('s1','video'); m.session('s2','video2'); m.link('s1','a'); m.link('s2','b');
    m.save({id:'f',client:'a',session:'s1',evidence:'segmento',text:'original',validated:true}); m.close();
    assert.equal(run({action:'remove',callId:'s2',id:'f'}).status,1);
    assert.equal(run({action:'exclude',callId:'s1',id:'f'}).status,0);
    let reopened = new ClientMemory(db); assert.equal(reopened.context('a','2026-12-15').length,0); reopened.close();
    assert.equal(run({action:'correct',callId:'s1',id:'f',text:'corregido'}).status,0);
    assert.equal(run({action:'include',callId:'s1',id:'f'}).status,0);
    reopened = new ClientMemory(db); assert.equal(reopened.context('a','2026-12-15')[0].text,'corregido'); reopened.close();
    assert.equal(run({action:'unlink',callId:'s1'}).status,0);
    reopened = new ClientMemory(db); assert.equal(reopened.db.prepare('SELECT manifest FROM sessions WHERE id=?').get('s1').manifest,'video'); reopened.close();
  } finally { rmSync(dir,{recursive:true,force:true}); }
});

test('migración crea copia verificable sin alterar origen ni sobrescribir destino', async () => {
  const { migrateCopy } = await import('./client_memory.mjs');
  const { readFileSync, writeFileSync } = await import('node:fs');
  const dir = mkdtempSync(join(tmpdir(), 'memory-migrate-')); const source = join(dir, 'source.db'), copy = join(dir, 'copy.db');
  try {
    const m = new ClientMemory(source); m.client('a','Ana'); m.close();
    const before = readFileSync(source); await migrateCopy(source, copy);
    assert.deepEqual(readFileSync(source), before);
    const migrated = new ClientMemory(copy); assert.equal(migrated.clients()[0].name,'Ana'); migrated.client('b','Otro'); migrated.close();
    assert.deepEqual(readFileSync(source), before);
    const existing = join(dir,'existing'); writeFileSync(existing,'preservar');
    await assert.rejects(migrateCopy(source,existing)); assert.equal(readFileSync(existing,'utf8'),'preservar');
    await assert.rejects(migrateCopy(source,source));
  } finally { rmSync(dir,{recursive:true,force:true}); }
});

test('marcador persiste por reunión sin asignar tiempos', () => {
  const dir = mkdtempSync(join(tmpdir(), 'bookmarks-')); const db = join(dir,'db.sqlite');
  const run = payload => spawnSync(process.execPath, [fileURLToPath(new URL('./client_memory_cli.mjs', import.meta.url))], {input:JSON.stringify({db,...payload}), encoding:'utf8'});
  try {
    assert.equal(run({action:'bookmarkSet',callId:'a',id:'sin-tiempo'}).status,0);
    assert.deepEqual(JSON.parse(run({action:'bookmarkGet',callId:'a'}).stdout), {segment_id:'sin-tiempo'});
    assert.equal(JSON.parse(run({action:'bookmarkGet',callId:'b'}).stdout),null);
  } finally { rmSync(dir,{recursive:true,force:true}); }
});

test('inicio y restauración pueden abrir la misma base nueva en paralelo', async t => {
  const {execFile} = await import('node:child_process');
  const root = mkdtempSync(join(tmpdir(),'echo-concurrent-'));
  t.after(()=>rmSync(root,{recursive:true,force:true}));
  const db = join(root,'first.sqlite');
  const cli = fileURLToPath(new URL('./client_memory_cli.mjs',import.meta.url));
  const open = action => new Promise((resolve,reject)=>{
    const child=execFile(process.execPath,[cli],(err,out)=>err?reject(err):resolve(out));
    child.stdin.end(JSON.stringify({action,db,callId:'synthetic'}));
  });
  const rows=await Promise.all(['workspace','linked','clients','workspace'].map(open));
  assert.deepEqual(rows,['[]','null','[]','[]']);
});

test('Nuevo cliente crea y vincula por identificador sin reemplazar una ficha existente',t=>{
  const dir=mkdtempSync(join(tmpdir(),'client-ui-'));
  t.after(()=>rmSync(dir,{recursive:true,force:true}));
  const run=payload=>spawnSync(process.execPath,[fileURLToPath(new URL('./client_memory_cli.mjs',import.meta.url))],{input:JSON.stringify({db:join(dir,'memory.db'),...payload}),encoding:'utf8'});
  const add={action:'newClient',name:'  Diseño Ñuble  '};
  const first=JSON.parse(run(add).stdout);
  const second=JSON.parse(run({...add,callId:'session'}).stdout);
  assert.equal(first.name,'Diseño Ñuble');
  assert.notEqual(first.id,second.id);
  assert.equal(run({...add,callId:'session'}).status,1);
  assert.equal(run({...add,name:' '}).status,1);
  assert.equal(JSON.parse(run({action:'linked',callId:'session'}).stdout).client.id,second.id);
  assert.equal(JSON.parse(run({action:'clients'}).stdout).length,2);
});
