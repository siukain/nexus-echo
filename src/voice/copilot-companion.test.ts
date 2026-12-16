import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { emptyMemory, parseAnalysis, parseSupport } from "./copilot-companion.js";
import { CopilotStore, newCall } from "./copilot-store.js";

test("ordinary, malformed and silent advice cannot trigger a spoken alert", () => {
  assert.equal(parseSupport("—"), null);
  assert.equal(parseSupport('{"focus":"respuesta truncada'), null);
  assert.equal(parseSupport("Pregunta por el presupuesto")?.critical, false);
  assert.equal(parseSupport('{"focus":"Precio","critical":"true","say":"habla"}')?.critical, false);
  assert.equal(parseSupport('{"focus":"Precio","critical":true,"say":"habla"}')?.critical, false);
  assert.equal(parseSupport('{"question":"¿Qué necesitas?","critical":false}')?.question, "¿Qué necesitas?");
});

test("critical speech is short and fenced JSON is accepted", () => {
  const support = parseSupport('```json\n' + JSON.stringify({ warning: "No prometas un plazo distinto al confirmado", critical: true,
    say: Array.from({ length: 25 }, () => "palabra").join(" ") }) + '\n```');
  assert.equal(support?.critical, true);
  assert.equal(support?.say.split(" ").length, 15);
});

test("invalid memory is rejected rather than erasing previous agreements", () => {
  assert.equal(parseAnalysis('{"memory":{"summary":"Se habló de precio"}}'), null);
  const result = parseAnalysis(JSON.stringify({ memory: { ...emptyMemory(), agreements: ["Enviar propuesta", "Enviar propuesta", null] } }));
  assert.deepEqual(result?.memory.agreements, ["Enviar propuesta"]);
});

test("call facts survive restart and remain archived separately after reset", () => {
  const directory = mkdtempSync(join(tmpdir(), "copilot-store-test-"));
  try {
    const store = new CopilotStore(directory);
    const call = newCall();
    call.memory.agreements = ["Reunión el viernes"];
    call.transcript.push({ speaker: "cliente", text: "Nos reunimos el viernes", ts: 1 });
    store.save(call);
    assert.deepEqual(new CopilotStore(directory).load(), call);
    store.archive(call);
    const next = newCall(); store.save(next);
    assert.notEqual(store.load().id, call.id);
    assert.deepEqual(store.load().memory.agreements, []);
    assert.deepEqual(JSON.parse(readFileSync(join(directory, call.id + ".json"), "utf8")).memory.agreements, call.memory.agreements);
  } finally { rmSync(directory, { recursive: true, force: true }); }
});

test("client memory is retrieved explicitly and never shared across customers", () => {
  const directory = mkdtempSync(join(tmpdir(), "copilot-client-test-"));
  try {
    const store = new CopilotStore(directory);
    const call = newCall(); call.clientKey = "Proyecto / DemoProyecto / contacto";
    call.memory.summary = "Necesita automatizar clasificación";
    call.memory.agreements = ["Enviar propuesta"];
    call.transcript.push({ speaker: "cliente", text: "Sí, envíala mañana", ts: 1 });
    store.archive(call);
    assert.deepEqual(store.loadClient(" proyecto / demoproyecto / contacto ").agreements, ["Enviar propuesta"]);
    assert.deepEqual(store.loadClient("empresa / Otro cliente"), emptyMemory());
    assert.deepEqual(store.loadClientTranscript("proyecto / demoproyecto / contacto"), ["cliente: Sí, envíala mañana"]);
    assert.deepEqual(newCall().previousMemory, emptyMemory());
  } finally { rmSync(directory, { recursive: true, force: true }); }
});
