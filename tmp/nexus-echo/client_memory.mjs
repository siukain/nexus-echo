// Local prototype. Media remain under the recording manifest's control.
import { DatabaseSync, backup } from 'node:sqlite';
import { copyFileSync, unlinkSync, constants } from 'node:fs';
import { randomUUID } from 'node:crypto';

export class ClientMemory {
  constructor(path) {
    this.db = new DatabaseSync(path);
    this.db.exec(`PRAGMA busy_timeout=3000;
      PRAGMA foreign_keys=ON;
      CREATE TABLE IF NOT EXISTS clients(id TEXT PRIMARY KEY, name TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS sessions(id TEXT PRIMARY KEY, client_id TEXT REFERENCES clients(id), manifest TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS facts(id TEXT PRIMARY KEY, client_id TEXT NOT NULL REFERENCES clients(id), session_id TEXT NOT NULL REFERENCES sessions(id), evidence TEXT NOT NULL, text TEXT NOT NULL, validated INTEGER NOT NULL, valid_until TEXT, manual INTEGER NOT NULL DEFAULT 0);
      CREATE TABLE IF NOT EXISTS bookmarks(call_id TEXT PRIMARY KEY, segment_id TEXT NOT NULL);
      CREATE TABLE IF NOT EXISTS deleted_facts(id TEXT PRIMARY KEY);
      CREATE TABLE IF NOT EXISTS excluded_facts(id TEXT PRIMARY KEY REFERENCES facts(id) ON DELETE CASCADE);
    `);
  }
  close() { this.db.close(); }
  client(id, name) { this.db.prepare('INSERT INTO clients VALUES (?,?)').run(id, name); }
  session(id, manifest) { this.db.prepare('INSERT INTO sessions VALUES (?,NULL,?)').run(id, manifest); }
  link(session, client) { this.db.prepare('UPDATE sessions SET client_id=? WHERE id=?').run(client, session); }
  unlink(session) { this.link(session, null); }
  save({id, client, session, evidence, text, validated, validUntil = null, manual = false}) {
    if (this.db.prepare('SELECT 1 FROM deleted_facts WHERE id=?').get(id)) return;
    const linked = this.db.prepare('SELECT 1 FROM sessions WHERE id=? AND client_id=?').get(session, client);
    if (!linked) throw Error('La sesión debe estar vinculada explícitamente al cliente');
    this.db.prepare(`INSERT INTO facts VALUES (?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET text=excluded.text, evidence=excluded.evidence, validated=excluded.validated, valid_until=excluded.valid_until, manual=excluded.manual WHERE facts.manual=0 AND facts.client_id=excluded.client_id AND facts.session_id=excluded.session_id`).run(id, client, session, evidence, text, Number(validated), validUntil, Number(manual));
  }
  correct(id, text) { this.db.prepare('UPDATE facts SET text=?, manual=1, validated=1 WHERE id=?').run(text, id); }
  remove(id) { this.db.exec('BEGIN IMMEDIATE'); try { this.db.prepare('INSERT OR IGNORE INTO deleted_facts VALUES (?)').run(id); this.db.prepare('DELETE FROM facts WHERE id=?').run(id); this.db.exec('COMMIT'); } catch (e) { this.db.exec('ROLLBACK'); throw e; } }
  context(client, today) { return this.db.prepare('SELECT f.id,f.session_id,f.evidence,f.text FROM facts f JOIN sessions s ON s.id=f.session_id AND s.client_id=f.client_id WHERE f.client_id=? AND f.id NOT IN (SELECT id FROM excluded_facts) AND f.validated=1 AND (f.valid_until IS NULL OR f.valid_until>=?) ORDER BY f.rowid DESC').all(client, today); }
  factForSession(call, id) {
    if (!this.db.prepare('SELECT f.id FROM facts f JOIN sessions s ON s.client_id=f.client_id WHERE s.id=? AND f.id=?').get(call, id)) throw Error('Antecedente no disponible para esta reunión');
  }
  exclude(call, id, excluded) {
    this.factForSession(call, id);
    if (excluded) this.db.prepare('INSERT OR IGNORE INTO excluded_facts VALUES (?)').run(id);
    else this.db.prepare('DELETE FROM excluded_facts WHERE id=?').run(id);
  }
  allForSession(call) {
    return this.db.prepare('SELECT f.id,f.session_id,f.evidence,f.text,(f.validated=1 AND (f.valid_until IS NULL OR f.valid_until>=date(\'now\')) AND EXISTS(SELECT 1 FROM sessions origin WHERE origin.id=f.session_id AND origin.client_id=f.client_id)) AS eligible,EXISTS(SELECT 1 FROM excluded_facts e WHERE e.id=f.id) AS excluded FROM facts f JOIN sessions s ON s.client_id=f.client_id WHERE s.id=? ORDER BY f.rowid DESC').all(call);
  }
  clients() { return this.db.prepare('SELECT id,name FROM clients ORDER BY name,id').all(); }
  prepare(session, client) {
    this.db.prepare("INSERT OR IGNORE INTO sessions VALUES (?,NULL,'')").run(session);
    this.link(session, client);
    return this.context(client, new Date().toISOString().slice(0,10));
  }
}

// Migrate a snapshot, never the original. Publishing refuses an existing destination.
export async function migrateCopy(source, destination) {
  if (!source || !destination || source === destination) throw Error('Elige una copia de destino distinta');
  const temporary = destination + '.' + randomUUID() + '.tmp';
  const original = new DatabaseSync(source, { readOnly: true });
  try {
    await backup(original, temporary);
    const copy = new ClientMemory(temporary);
    try {
      const check = copy.db.prepare('PRAGMA integrity_check').get();
      if (Object.values(check)[0] !== 'ok') throw Error('La copia no supera la verificación de integridad');
      const foreignKeys = copy.db.prepare('PRAGMA foreign_key_check').all();
      if (foreignKeys.length) throw Error('La copia contiene referencias inválidas');
    } finally { copy.close(); }
    copyFileSync(temporary, destination, constants.COPYFILE_EXCL);
  } finally {
    original.close();
    try { unlinkSync(temporary); } catch (e) { if (e.code !== 'ENOENT') throw e; }
  }
}

