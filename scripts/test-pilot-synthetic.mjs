import assert from 'node:assert/strict';
import {ClientMemory} from '../tmp/nexus-echo/client_memory.mjs';
import {spawn, execFileSync} from 'node:child_process';
import {mkdtempSync, existsSync, readFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {once} from 'node:events';

function binary(manifest, name) {
  const log = execFileSync('cargo', ['test', '--locked', '--manifest-path', manifest, '--bin', name,
    '--no-run', '--message-format=json'], {encoding:'utf8', maxBuffer:32*1024*1024, stdio:['ignore','pipe','inherit']});
  const artifact = log.trim().split(/\r?\n/).map(line=>JSON.parse(line))
    .find(row => row.target?.name===name && row.executable && row.profile?.test);
  if (!artifact) throw new Error('Falta el ejecutable de pruebas ' + name);
  return artifact.executable;
}
const server = binary('rust/app/Cargo.toml','pilot');
const worker = binary('tmp/nexus-echo/Cargo.toml','capture-worker');
const ui = binary('tmp/nexus-echo/Cargo.toml','nexus-echo');
const dir = mkdtempSync(join(tmpdir(),'meeting-synthetic-'));
const options = {stdio:'inherit', windowsHide:true,
  env:{...process.env, GPUI_UI_BACKEND_FIXTURE_DIR:dir, GPUI_CAPTURE_WORKER_FIXTURE:worker}};
const backend = spawn(server, ['external_ui_uses_isolated_native_backend','--ignored','--nocapture'],options);
const exit = once(backend,'exit');
try {
  const deadline = Date.now()+30000;
  while(!existsSync(join(dir,'ready.json'))) {
    if (backend.exitCode!==null || Date.now()>deadline) throw new Error('El servidor de prueba no arrancó');
    await delay(100);
  }
  execFileSync(ui, ['synthetic_live_meeting_uses_the_worker_and_server','--ignored','--nocapture'], {...options, timeout:90000});
  if (!existsSync(join(dir,'finish'))) throw new Error('La interfaz no completó la prueba');
  const timer = setTimeout(()=>backend.kill(),30000);
  const [code] = await exit;
  clearTimeout(timer);
  if(code!==0 || !existsSync(join(dir,'result.json'))) throw new Error('Validación de servidor incompleta');
  // Exercise persistence using actual output of the synthetic GPUI conversation.
  const review = JSON.parse(readFileSync(join(dir,'meeting-review.json'),'utf8'));
  const {callId} = JSON.parse(readFileSync(join(dir,'ready.json'),'utf8'));
  const segment = review.segments.find(s => s.text.includes('ui:cliente:0'));
  assert.ok(segment?.id && callId, 'Missing source identifiers');
  const db = join(dir,'memory.sqlite');
  let memory = new ClientMemory(db);
  try {
    memory.client('a','Ejemplo');
    memory.client('b','Ejemplo');
    memory.prepare(callId,'a');
    memory.save({id:'verified',client:'a',session:callId,evidence:segment.id,text:segment.text,validated:true});
  } finally { memory.close(); }
  memory = new ClientMemory(db);
  try {
    const rows = memory.prepare('follow-up','a');
    assert.equal(rows.length,1);
    assert.equal(rows[0].evidence,segment.id);
    assert.equal(rows[0].text,segment.text);
    assert.deepEqual(memory.prepare('other','b'),[]);
    memory.remove('verified');
    assert.deepEqual(memory.prepare('follow-up','a'),[]);
    console.log('GPUI → revisión → SQLite → reinicio y aislamiento: OK');
  } finally { memory.close(); }
} finally {
  if(backend.exitCode===null) backend.kill();
}

