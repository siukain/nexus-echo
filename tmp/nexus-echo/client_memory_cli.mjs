import { ClientMemory, migrateCopy } from './client_memory.mjs';
import { readFileSync } from 'node:fs';
import { randomUUID } from 'node:crypto';
try {
  const input = JSON.parse(readFileSync(0, 'utf8'));
  if (typeof input.db !== 'string' || !input.db) throw Error('Falta base local');
  if (input.action === 'integrations') {
    const {loadSource,calendarTime} = await import('./src/integrations.mjs');
    const data = await loadSource(input);
    for (const row of data.rows ?? []) if (row.kind === 'event') row.time = calendarTime(row.start);
    process.stdout.write(JSON.stringify(data));
  } else if (input.action === 'migrateCopy') {
    if (typeof input.destination !== 'string' || !input.destination) throw Error('Falta destino de copia');
    await migrateCopy(input.db, input.destination);
    process.stdout.write(JSON.stringify({ok:true}));
  } else {
  const memory = new ClientMemory(input.db);
  try {
    let result;
    if (input.action === 'linked' && typeof input.callId === 'string') {
      const client = memory.db.prepare('SELECT c.id,c.name FROM clients c JOIN sessions s ON s.client_id=c.id WHERE s.id=?').get(input.callId);
      result = client ? {client, facts:memory.context(client.id,new Date().toISOString().slice(0,10))} : null;
    }
    else if (input.action === 'workspace') {
      const today = new Date().toISOString().slice(0,10);
      const sessions = memory.db.prepare('SELECT id FROM sessions WHERE client_id=? ORDER BY rowid DESC');
      result = memory.clients().map(client => ({
        ...client, sessions:sessions.all(client.id).map(row=>row.id), facts:memory.context(client.id,today)
      }));
    }
    else if (input.action === 'clients') result = memory.clients();
    else if (input.action === 'newClient' && typeof input.name==='string' && input.name.trim() && input.name.length<=800) {
      const name=input.name.trim(), id=randomUUID();
      memory.db.exec('BEGIN IMMEDIATE');
      try {
        memory.client(id,name);
        if (input.callId) {
          if(typeof input.callId!=='string') throw Error('Reunión inválida');
          const current=memory.db.prepare('SELECT client_id FROM sessions WHERE id=?').get(input.callId);
          if(current?.client_id) throw Error('La reunión ya tiene cliente');
          memory.prepare(input.callId,id);
        }
        memory.db.exec('COMMIT');
        result={id,name};
      } catch(error) { memory.db.exec('ROLLBACK'); throw error; }
    }
    else if (input.action === 'create' && typeof input.name === 'string' && input.name.trim() && input.name.length <= 800) { memory.client(randomUUID(), input.name.trim()); result = memory.clients(); }
    else if (input.action === 'prepare' && typeof input.callId === 'string' && input.callId && typeof input.clientId === 'string' && input.clientId) result = memory.prepare(input.callId, input.clientId);
    else if (input.action === 'save' && typeof input.callId === 'string' && typeof input.evidence === 'string' && input.evidence && typeof input.text === 'string' && input.text.trim()) {
      const session = memory.db.prepare('SELECT client_id FROM sessions WHERE id=?').get(input.callId);
      if (!session?.client_id) throw Error('Vincula primero la reunión a una ficha');
      memory.save({id:randomUUID(), client:session.client_id, session:input.callId, evidence:input.evidence, text:input.text, validated:true, manual:true});
      result = {ok:true};
    }
    else if (input.action === 'bookmarkGet' && typeof input.callId === 'string' && input.callId) result = memory.db.prepare('SELECT segment_id FROM bookmarks WHERE call_id=?').get(input.callId) ?? null;
    else if (input.action === 'bookmarkSet' && typeof input.callId === 'string' && input.callId && typeof input.id === 'string' && input.id) { memory.db.prepare('INSERT INTO bookmarks VALUES (?,?) ON CONFLICT(call_id) DO UPDATE SET segment_id=excluded.segment_id').run(input.callId, input.id); result = {ok:true}; }
    else if (['list', 'correct', 'remove', 'exclude', 'include', 'unlink'].includes(input.action) && typeof input.callId === 'string' && input.callId) {
      if (input.action === 'unlink') { memory.unlink(input.callId); result = []; }
      else if (input.action === 'list') result = memory.allForSession(input.callId);
      else {
        if (typeof input.id !== 'string' || !input.id) throw Error('Falta antecedente');
        memory.factForSession(input.callId, input.id);
        if (input.action === 'correct') {
          if (typeof input.text !== 'string' || !input.text.trim()) throw Error('Falta corrección');
          memory.correct(input.id, input.text.trim());
        } else if (input.action === 'remove') memory.remove(input.id);
        else memory.exclude(input.callId, input.id, input.action === 'exclude');
        result = memory.allForSession(input.callId);
      }
    }
    else throw Error('Acción inválida');
    process.stdout.write(JSON.stringify(result));
  } finally { memory.close(); }
  }
} catch (e) { process.stderr.write(String(e.message)); process.exitCode = 1; }
