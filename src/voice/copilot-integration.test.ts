import {CopilotStore,newCall} from "./copilot-store.js";
import { test } from "node:test";
import assert from "node:assert/strict";
import http from "node:http";
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, mkdirSync, existsSync, cpSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { resolve } from "node:path";
import { Script } from "node:vm";
import { setTimeout as delay } from "node:timers/promises";

test("written companion flow, critical-only speech and reset isolation with local mocks", { timeout: 20000 }, async (t) => {
  let ttsCalls = 0;
  const sttPaths: string[] = [];
  let sttHealth = 0;
  const prompts: string[] = [];
  const models: string[] = [];
  const mock = http.createServer(async (req, res) => {
    let raw = ""; for await (const part of req) raw += part;
    if (req.url === "/v1/chat/completions") {
      models.push(JSON.parse(raw).model);
      const prompt = JSON.parse(raw).messages.at(-1).content as string;
      prompts.push(prompt);
      if (prompt.includes("Consulta escrita: lenta")) await delay(400);
      const critical = prompt.includes("Consulta escrita: crítica");
      const support = { focus: critical ? "Hay un compromiso incompatible" : "Explora el impacto del problema",
        question: "¿Qué costo tiene hoy?", objection: "", warning: critical ? "El plazo ofrecido contradice el confirmado" : "", critical,
        say: critical ? "Revisa el plazo antes de comprometerlo" : "" };
      res.setHeader("Content-Type", "application/json");
      res.end(JSON.stringify({ choices: [{ message: { content: JSON.stringify(support) } }] }));
    } else if (req.url === "/health") {
      sttHealth++; res.setHeader("Content-Type", "application/json"); res.end(JSON.stringify({status:"ok"}));
    } else if (req.url === "/transcribe") {
      sttPaths.push(req.url);
      if (JSON.parse(raw).audio === "slow") await delay(400);
      res.setHeader("Content-Type", "application/json");
      res.end(JSON.stringify({ transcript_segments: [{ start: 0, end: 1, text: JSON.parse(raw).audio === "old-context" ? "Ya aclaramos que la primera etapa es el saldo de validación." : "Necesitamos resolver el costo", speaker: null }] }));
    } else if (req.method === "POST" && req.url === "/") {
      ttsCalls++; await delay(600); res.setHeader("Content-Type", "audio/wav"); res.end("fake-wave");
    } else { res.setHeader("Content-Type", "application/json"); res.end("{}"); }
  });
  await new Promise<void>((done) => mock.listen(0, "127.0.0.1", done));
  t.after(() => new Promise<void>((done) => {
    mock.close(() => done());
    mock.closeAllConnections();
  }));
  const mockPort = (mock.address() as { port: number }).port;
  const reserve = http.createServer();
  await new Promise<void>((done) => reserve.listen(0, "127.0.0.1", done));
  const port = (reserve.address() as { port: number }).port;
  await new Promise<void>((done) => reserve.close(() => done()));
  mkdirSync(resolve("tmp"), { recursive: true });
  const data = mkdtempSync(resolve("tmp/copilot-integration-"));
  t.after(() => rmSync(data, { recursive: true, force: true }));
  const projectRoot=resolve(data,'project');
  mkdirSync(resolve(projectRoot,'src/voice'),{recursive:true});
  cpSync(resolve('src/prompts'),resolve(projectRoot,'src/prompts'),{recursive:true});
  cpSync(resolve('src/voice/copilot-audio-worklet.js'),resolve(projectRoot,'src/voice/copilot-audio-worklet.js'));
  writeFileSync(resolve(projectRoot,'.env.models'),JSON.stringify({ollama:'qwen3:4b'}));
  // A valid legacy snapshot may predate the support field. Keep its template semantics.
  const legacy=newCall();delete (legacy as Partial<typeof legacy>).support;
  new CopilotStore(resolve(data,'copilot-calls')).save(legacy);
  const compiledServer = fileURLToPath(new URL("./copilot-server.js", import.meta.url));
  const serverArgs = existsSync(compiledServer) ? [compiledServer] : ["--import", "tsx", "src/voice/copilot-server.ts"];
  const child = spawn(process.execPath, serverArgs, {
    cwd: process.cwd(), stdio: ["ignore", "pipe", "pipe"], env: { ...process.env,
      OPENAI_API_KEY: "", OPENROUTER_API_KEY: "", COPILOT_BRAIN: "ollama", COPILOT_PORT: String(port),
      OLLAMA_BASE_URL: `http://127.0.0.1:${mockPort}`, DIARIZE_URL: `http://127.0.0.1:${mockPort}`,
      TTS_URL: `http://127.0.0.1:${mockPort}`, COPILOT_DATA_DIR: data,
      COPILOT_ROOT: projectRoot, COPILOT_OLLAMA_MODEL: "overridden:1b", COPILOT_TRANSCRIPTION: "whisper",
      TLS_CERT_PATH: resolve(data, "missing-cert"), TLS_KEY_PATH: resolve(data, "missing-key"),
      COPILOT_DEBOUNCE_MS: "10000", COPILOT_DEEP_INTERVAL_MS: "3600000" },
  });
  // Subscribe before probing readiness. A failed import can end the server immediately.
  const closed = new Promise<void>((done) => child.once("close", () => done()));
  child.on("error", (err) => { logs += err.message; });
  let logs = ""; child.stdout.on("data", (b) => { logs += b; }); child.stderr.on("data", (b) => { logs += b; });
  const base = `http://127.0.0.1:${port}`;
  const post = (path: string, body = {}) => fetch(base + path, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
  const sseAbort = new AbortController();
  const secondAbort=new AbortController();
  const events: Record<string, any>[] = [];
  try {
    let up = false;
    for (let i = 0; i < 60; i++) {
      if (child.exitCode !== null || child.signalCode !== null || !child.pid) break;
      try { if ((await fetch(base + "/state")).ok) { up = true; break; } } catch {}
      await delay(50);
    }
    assert.ok(up, logs);
    assert.equal((await fetch(base + "/health")).status,200); assert.equal(sttHealth,1);
    assert.equal((await post("/enroll", {})).status,404); assert.equal((await fetch(base + "/voices")).status,404);
    const page = await (await fetch(base)).text();
    assert.ok(!page.includes("enrollPanel"));
    new Script(page.match(/<script>([\s\S]*?)<\/script>/)![1]); // TypeScript doesn't inspect embedded JS.
    const response = await fetch(base + "/events", { signal: sseAbort.signal });
    void (async () => {
      const reader = response.body!.getReader(); let buffer = "";
      try {
        while (true) {
          const chunk = await reader.read(); if (chunk.done) break;
          buffer += new TextDecoder().decode(chunk.value);
          let end: number;
          while ((end = buffer.indexOf("\n\n")) >= 0) {
            const message = buffer.slice(0, end); buffer = buffer.slice(end + 2);
            if (message.startsWith("data: ")) events.push(JSON.parse(message.slice(6)));
          }
        }
      } catch {}
    })();
    const waitFor = async (predicate: () => boolean) => {
      for (let i = 0; i < 100; i++) { if (predicate()) return; await delay(20); }
      assert.fail("No llegó el evento esperado: " + JSON.stringify(events));
    };
    await waitFor(() => !!events.find((e) => e.state));
    assert.equal(events.find((e) => e.state)!.audioPolicy, "off", "New meetings default to silent advice");
    const id = events.find((e) => e.state)!.callId;
    // A new tab must not steal the first tab's subsequent transcript/advice.
    const secondResponse=await fetch(base+'/events',{signal:secondAbort.signal});
    const secondReader=secondResponse.body!.getReader();await secondReader.read();
    assert.equal((await post('/brain',{brain:'openai'})).status,400);
    assert.equal((await (await fetch(base+'/brain')).json()).current,'ollama');
    assert.equal((await post('/brain',{brain:'ollama',autoAdvice:false,autoMemory:false})).status,200);
    assert.equal((await (await fetch(base+'/brain')).json()).automaticAdvice,false);
    const gap={callId:id,id:'test-gap',startMs:10,endMs:20,channel:'cliente',reason:'audio desconectado'};
    assert.equal((await post('/capture-gap',gap)).status,204);assert.equal((await post('/capture-gap',gap)).status,204);
    const reviewed=await (await fetch(base+'/meeting-review/current')).json();
    assert.equal(reviewed.captureGaps.length,1);assert.match(reviewed.coverage,/incompleta/);
    assert.equal((await fetch(base+'/copilot-audio-worklet.js')).status,200);
    assert.equal((await post("/context", { text: "Plazo confirmado: seis semanas" })).status, 200);
    assert.equal((await post("/transcribe-chunk", { audio: "sample", chunkStartMs: Date.now(), speaker: "mezcla", callId: id })).status, 400);
    assert.equal((await post("/transcribe-chunk", { audio: "sample", chunkStartMs: Date.now(), speaker: "cliente", callId: id })).status, 204);
    assert.deepEqual(sttPaths, ["/transcribe"]);
    const retryChunk={audio:'sample',id:'stable-id',chunkStartMs:Date.now(),speaker:'cliente',callId:id};
    assert.equal((await post('/transcribe-chunk',retryChunk)).status,204);
    assert.equal((await post('/transcribe-chunk',retryChunk)).status,204);
    assert.equal(sttPaths.length,2,'Acknowledgement retry must not duplicate transcription');
    assert.equal((await post('/transcribe-chunk',{audio:'old-context',chunkStartMs:Date.now()-600000,speaker:'yo',callId:id})).status,204);
    assert.equal((await post("/ask", { question: "¿Qué pregunto?" })).status, 202);
    await waitFor(() => events.some((e) => e.support?.question));
    assert.equal(ttsCalls, 0, "Ordinary written advice must not invoke TTS");
    assert.equal(models[0],"qwen3:4b", "Saved local model must reach the Ollama request after startup");
    assert.ok(prompts.at(-1)!.includes('Ya aclaramos que la primera etapa es el saldo de validación.'),'Unsummarized context older than 90 seconds must survive into the advice prompt');
    assert.ok(prompts.at(-1)!.includes('Plazo confirmado: seis semanas'),'Meeting context must accompany recent dialogue');
    assert.ok(prompts[0].includes('[ÚLTIMO APOYO MOSTRADO, no repetir ni confundir con acuerdos]\nundefined'),'Legacy missing support keeps original interpolation rather than crashing the native string binding');
    assert.equal((await post("/audio-policy", { policy: "critical" })).status, 200);
    assert.equal((await post("/ask", { question: "crítica" })).status, 202);
    await waitFor(() => events.some((e) => e.support?.critical));
    assert.equal(events.filter((e) => e.audio).length, 0, "Text must arrive before synthesis");
    await waitFor(() => events.some((e) => e.audio && e.critical));
    assert.equal(ttsCalls, 1);
    const delayed = post("/transcribe-chunk", { audio: "slow", chunkStartMs: Date.now(), speaker: "yo", callId: id });
    await delay(80);
    assert.equal((await post("/reset")).status, 200);
    assert.ok([409, 502].includes((await delayed).status));
    await waitFor(() => events.some((e) => e.reset));
    const after = events.slice(events.findIndex((e) => e.reset) + 1);
    assert.ok(!after.some((e) => e.transcriptSegments || e.advice || e.audio), "Old call output must not leak after reset");
    assert.equal((await post("/transcribe-chunk", { audio: "sample", chunkStartMs: Date.now(), speaker: "yo", callId: id })).status, 409);
    const state = await (await fetch(base + "/state")).json();
    assert.notEqual(state.callId, id);
    assert.equal(state.support, null);
    assert.equal(state.memory.summary, "");
    assert.equal((await post("/context", { text: "Nueva llamada" })).status, 200);
    assert.equal((await post("/ask", { question: "lenta" })).status, 202);
    await delay(50);
    assert.equal((await post("/reset")).status, 200);
    await delay(450);
    const lastReset = events.map((e) => !!e.reset).lastIndexOf(true);
    assert.ok(!events.slice(lastReset + 1).some((e) => e.support || e.audio || e.error), "Old model response must not leak into the new call");
  } finally {
    sseAbort.abort(); secondAbort.abort();
    if (child.pid && child.exitCode === null && child.signalCode === null) child.kill();
    const force = setTimeout(() => child.kill("SIGKILL"), 2000);
    try { await closed; } finally { clearTimeout(force); }
  }
});
