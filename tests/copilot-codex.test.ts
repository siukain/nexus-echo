import test from "node:test";
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { PassThrough } from "node:stream";
import type { spawn } from "node:child_process";
import { codexEnvironment, parseCodexText, runCodex, runCodexProcess } from "../src/voice/copilot-codex.js";

function fakeSpawn() {
  const child = Object.assign(new EventEmitter(), { stdout: new PassThrough(), stderr: new PassThrough(), stdin: new PassThrough(), kill: () => { killed = true; return true; } });
  let killed = false;
  const fn = (() => child) as unknown as typeof spawn;
  return { child, fn, killed: () => killed };
}

test("extracts complete agent messages and ignores tool events", () => {
  assert.equal(parseCodexText([
    JSON.stringify({ type: "item.completed", item: { type: "command_execution", output: "ignored" } }),
    JSON.stringify({ type: "item.completed", item: { type: "agent_message", text: "Consejo" } }),
    JSON.stringify({ type: "turn.completed" }),
  ].join("\n")), "Consejo");
});
test("rejects turn failures even after partial text", () => {
  assert.throws(() => parseCodexText('{"type":"item.completed","item":{"type":"agent_message","text":"partial"}}\n{"type":"turn.failed"}'));
  assert.throws(() => parseCodexText('{"type":"turn.completed"}'));
  assert.throws(() => parseCodexText('invalid-json'));
});
test("API credentials are removed only from the child environment", () => {
  const previous = process.env.CODEX_API_KEY;
  process.env.CODEX_API_KEY = "test-only";
  try {
    const env = codexEnvironment();
    assert.equal(env.CODEX_API_KEY, undefined);
    assert.equal(env.OPENAI_API_KEY, undefined);
    assert.equal(process.env.CODEX_API_KEY, "test-only");
  } finally {
    if (previous === undefined) delete process.env.CODEX_API_KEY; else process.env.CODEX_API_KEY = previous;
  }
});
test("pre-aborted requests never launch account calls", async () => {
  const controller = new AbortController();
  controller.abort();
  await assert.rejects(runCodex("test", "test", controller.signal), /cancelado/);
});
test("missing executable fails without using an alternative provider", async () => {
  const previous = process.env.COPILOT_CODEX_BIN;
  process.env.COPILOT_CODEX_BIN = "nonexistent-copilot-codex-test-executable";
  try { await assert.rejects(runCodex("test", "test"), /iniciar sesión/); }
  finally { if (previous === undefined) delete process.env.COPILOT_CODEX_BIN; else process.env.COPILOT_CODEX_BIN = previous; }
});

test("timeout terminates a stalled child and rejects", async () => {
  const previous = process.env.COPILOT_CODEX_TIMEOUT_MS;
  process.env.COPILOT_CODEX_TIMEOUT_MS = "20";
  const fake = fakeSpawn();
  try {
    await assert.rejects(runCodexProcess("test", "test", undefined, undefined, fake.fn), /fuera de tiempo/);
    assert.equal(fake.killed(), true);
  } finally { if (previous === undefined) delete process.env.COPILOT_CODEX_TIMEOUT_MS; else process.env.COPILOT_CODEX_TIMEOUT_MS = previous; }
});
test("abort during inference kills child and ignores later completion", async () => {
  const fake = fakeSpawn();
  const controller = new AbortController();
  const promise = runCodexProcess("test", "test", controller.signal, undefined, fake.fn);
  controller.abort();
  await assert.rejects(promise, /cancelado/);
  assert.equal(fake.killed(), true);
  fake.child.stdout.write('{"type":"item.completed","item":{"type":"agent_message","text":"late"}}\n');
  fake.child.emit("close", 0);
});
test("nonzero child exit rejects even with text output", async () => {
  const fake = fakeSpawn();
  const promise = runCodexProcess("test", "test", undefined, undefined, fake.fn);
  fake.child.stdout.write('{"type":"item.completed","item":{"type":"agent_message","text":"partial"}}\n');
  fake.child.emit("close", 1);
  await assert.rejects(promise, /No se usó API alternativa/);
});
