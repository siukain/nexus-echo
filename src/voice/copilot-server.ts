/** Servidor local del copiloto de reuniones. */

import "dotenv/config";
import {contextEntryIndexes,adviceContextPrefix,advicePrompt} from './copilot-advice-policy.js';

import { advicePresentationScript } from "./copilot-usability-ui.js";
import { RealtimeTranscriptionAPI } from "./copilot-realtime.js";
import { realtimeBrowserScript } from "./copilot-realtime-ui.js";
import { recorderUI } from "./copilot-recorder-ui.js";
import { LiveLab } from "./copilot-live.js";
import { CredentialSettings } from "./copilot-settings.js";
import { OpenAIBrain } from "./copilot-openai.js";
import { CopilotEvents } from "./copilot-events.js";
import { agendaCallContext } from "./meeting-agenda-context.js";
import { MeetingReviewStore } from "./meeting-review-store.js";
import { MeetingReviewAPI } from "./meeting-review-api.js";
import { copilotWorkflowUI } from "./copilot-workflow-ui.js";
import { meetingReviewUI } from "./meeting-review-ui.js";
import { runCodex, codexChatGPTStatus } from "./copilot-codex.js";
import http from "node:http";
import https from "node:https";
import type { IncomingMessage, ServerResponse } from "node:http";
import { spawn } from "node:child_process";
import OpenAI from "openai";
import { readFileSync, existsSync, readdirSync, appendFileSync, writeFileSync, renameSync } from "node:fs";
import { resolve, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseSupport, parseAnalysis, SUPPORT_CONTRACT, MEMORY_CONTRACT } from "./copilot-companion.js";
import { CopilotStore, newCall } from "./copilot-store.js";

const __dirname = dirname(fileURLToPath(import.meta.url));
const APP_ROOT = resolve(__dirname, "../../");
const ROOT = process.env.COPILOT_ROOT ?? APP_ROOT;

function assetPath(...parts: string[]): string {
  const override = resolve(ROOT, ...parts);
  return ROOT !== APP_ROOT && existsSync(override) ? override : resolve(APP_ROOT, ...parts);
}

const credentialSettings = new CredentialSettings(ROOT);
credentialSettings.load();

const COPILOT_PORT = parseInt(process.env.COPILOT_PORT ?? process.env.PORT ?? "3003", 10);
// El Web Speech API de Chrome exige un "contexto seguro" real para reconocer voz — a
// diferencia de getUserMedia, el flag de desarrollo unsafely-treat-insecure-origin-as-secure
// NO alcanza para el backend de reconocimiento (falla con error "network"). Por eso este
// server sirve HTTPS con un certificado autofirmado si TLS_CERT_PATH/TLS_KEY_PATH existen;
// Chrome deja usar la página igual con "Avanzado → Continuar" ante el certificado no confiable.
const TLS_CERT_PATH = process.env.TLS_CERT_PATH ?? resolve(ROOT, "certs/copilot-cert.pem");
const TLS_KEY_PATH = process.env.TLS_KEY_PATH ?? resolve(ROOT, "certs/copilot-key.pem");
const TTS_URL = process.env.TTS_URL ?? "http://localhost:15002";
const DIARIZE_URL = process.env.DIARIZE_URL ?? "http://localhost:15003";
// Cerebro del consejo: "codex" (default, suscripción ChatGPT); "openrouter" usa la API de OpenRouter — una llamada HTTP
// directa, ~1.5-2s (el susurro real). "cli" usa `claude --print` con la sesión logueada de
// el usuario (gratis pero ~10-16s: el arnés del CLI hace un piso de latencia inevitable, medido).
// "ollama" corre un modelo local (gratis, máxima privacidad) — hoy no disponible: el server
// no tiene RAM libre para cargarlo (ver /brain para el detalle). `let` a propósito: se puede
// cambiar en caliente desde la página, sin reiniciar el proceso.
let COPILOT_BRAIN = process.env.COPILOT_BRAIN ?? "codex";
const VALID_BRAINS = ["codex", "openai", "openrouter", "cli", "ollama"];

// Modelo del CLI de Claude (rama "cli"). Haiku 4.5: el más rápido, sin "adaptive thinking".
const COPILOT_MODEL = process.env.COPILOT_MODEL ?? "claude-haiku-4-5";

// Modelo del análisis profundo para modos anteriores a Codex.
// Sonnet: mejor lectura de patrones que Haiku, sin costo de latencia perceptible porque este
// carril corre en segundo plano cada 30s, no bloquea el susurro rápido.
const COPILOT_DEEP_MODEL = process.env.COPILOT_DEEP_MODEL ?? "claude-sonnet-5";

// Modelo de OpenRouter (rama "openrouter"). Gemini 3.5 Flash por defecto: en las pruebas dio
// el mejor equilibrio — consejo correcto ante objeción Y silencio ("—") ante charla fluida,
// a ~1.5-2s. gemini-3.1-flash-lite es un poco más rápido pero más "eager" (interrumpe de más).
const COPILOT_OR_MODEL = process.env.COPILOT_OR_MODEL ?? "google/gemini-3.5-flash";
const openrouter = process.env.OPENROUTER_API_KEY
  ? new OpenAI({ baseURL: "https://openrouter.ai/api/v1", apiKey: process.env.OPENROUTER_API_KEY })
  : null;

const apiBrain = new OpenAIBrain(process.env.OPENAI_API_KEY
  ? new OpenAI({ apiKey: process.env.OPENAI_API_KEY, baseURL: "https://api.openai.com/v1" }) : null,
  process.env.COPILOT_OPENAI_MODEL ?? "gpt-6.1-terra",
  process.env.COPILOT_OPENAI_DEEP_MODEL ?? process.env.COPILOT_OPENAI_MODEL ?? "gpt-6.1-terra");
let lastInference: { provider: string; model: string; completedAt: number; responseMs: number; inputTokens?: number; outputTokens?: number } | null = null;
let automaticAdvice = true;
let automaticMemory = true;
let lastAutoAdviceAt = 0;
const AUTO_MIN_INTERVAL_MS = Math.max(1000, Number(process.env.COPILOT_AUTO_MIN_INTERVAL_MS) || 20000);
const DEEP_MIN_NEW_CHARS = Math.max(1, Number(process.env.COPILOT_DEEP_MIN_NEW_CHARS) || 400);
function providerLabel(): string {
  return COPILOT_BRAIN === 'openai' ? `OpenAI API (${apiBrain.deepModel}); facturación por tokens; sin fallback`
    : COPILOT_BRAIN === 'codex' ? 'Codex / sesión ChatGPT; consume límites; sin fallback'
    : `${COPILOT_BRAIN}; proveedor seleccionado; sin fallback`;
}
// Silencio en el consejo automático tras esta pausa de la transcripción. Más alto que un
// debounce de chat normal a propósito: una llamada real tiene pausas naturales, y no queremos
// disparar consejo a mitad de una frase de nadie.
const AUTO_DEBOUNCE_MS = parseInt(process.env.COPILOT_DEBOUNCE_MS ?? "1500", 10);
// Ventana de contexto que se manda a Claude en cada consejo — suficiente para "el último
// intercambio", no la llamada entera (evita prompts gigantes en llamadas largas).
const CONTEXT_WINDOW_MS = parseInt(process.env.COPILOT_CONTEXT_WINDOW_MS ?? "90000", 10);
const SILENCE_SENTINEL = "—";

// Cada cuánto se dispara el análisis profundo automático (carril lento, en paralelo al
// susurro rápido). Más espaciado a propósito — es una lectura de patrón, no reacciona a
// cada frase.
const DEEP_INTERVAL_MS = parseInt(process.env.COPILOT_DEEP_INTERVAL_MS ?? "60000", 10);

// Log permanente, nunca se borra ni se resume — a diferencia del historial de la sesión de
// Claude (que sí se trunca cada 15 mensajes) y del buffer en memoria (que "Nueva llamada"
// limpia). Decisión explícita de el usuario: quiere el registro completo para siempre, separado
// de lo que usa la sesión en vivo para dar consejo (así una llamada no contamina a la otra).
const COPILOT_DATA_DIR = process.env.COPILOT_DATA_DIR ?? resolve(ROOT, "data");
const HISTORY_LOG_PATH = resolve(COPILOT_DATA_DIR, "copilot-history.jsonl");
const store = new CopilotStore(resolve(COPILOT_DATA_DIR, "copilot-calls"));
let currentCall = store.load();
const reviewStore = new MeetingReviewStore(resolve(COPILOT_DATA_DIR, "meeting-reviews"), resolve(ROOT, "Pautas"));
const reviewAPI = new MeetingReviewAPI(reviewStore, (prompt, instructions, signal) => getAdvice(prompt, instructions, signal, true), (event) => sseSend(event as Record<string, unknown>), deleteMeetingCall, syncAgendaContext, providerLabel);
function deleteMeetingCall(id: string, clearClient?: string): Record<string, unknown> {
  store.deleteCall(id, clearClient);
  let unidentified = 0;
  if (existsSync(HISTORY_LOG_PATH)) {
    const kept = readFileSync(HISTORY_LOG_PATH, 'utf8').split(/\r?\n/).filter(line => {
      if (!line.trim()) return false;
      try { const entry = JSON.parse(line); if (!entry.callId) unidentified++; return entry.callId !== id; }
      catch { unidentified++; return true; }
    });
    writeFileSync(HISTORY_LOG_PATH + '.tmp', kept.join('\n') + '\n'); renameSync(HISTORY_LOG_PATH + '.tmp', HISTORY_LOG_PATH);
  }
  if (currentCall.id === id) {
    callEpoch++;for (const c of activeControllers) c.abort();activeControllers.clear();
    currentCall = newCall();transcriptBuffer=[];callContext='';clientLabelOverride=null;saveCall();
    sseSend({ reset:true,callId:currentCall.id,context:'',contextFromAgenda:false });
  }
  return { sharedAgenda:'La pauta de Pautas se conserva como artefacto compartido.', sharedMemory:clearClient?'Memoria comercial del cliente eliminado explícitamente':'Memoria comercial compartida conservada; usa clearClientMemory con clave exacta si deseas eliminarla.', unidentifiedHistoryEntries:unidentified };
}
const retentionDays = Number(process.env.COPILOT_RETENTION_DAYS ?? '0');
// Explicit opt-in; never deletes pre-existing archives by default.
// Run after initialization to avoid resetting partially initialized state.
setTimeout(() => { for (const id of store.expiredCallIds(retentionDays)) { reviewAPI.cancel(id); deleteMeetingCall(id); reviewStore.delete(id); } }, 0);
let callEpoch = 0;
const activeControllers = new Set<AbortController>();
let audioPolicy: "critical" | "off" = "off";

function saveCall(): void {
  currentCall.context = callContext;
  currentCall.clientLabel = clientLabelOverride;
  currentCall.transcript = transcriptBuffer;
  try { store.save(currentCall); }
  catch (err) { console.error("[copilot] No se pudo guardar la memoria:", err); sseSend({ error: "No se pudo guardar la memoria local" }); }
}

async function callFetch(url: string, init: RequestInit = {}, timeoutMs = 15000): Promise<Response> {
  const controller = new AbortController();
  activeControllers.add(controller);
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const response = await fetch(url, { ...init, signal: controller.signal });
    // Consume within the timeout; downstream handlers can still use .json/.arrayBuffer.
    const body = await response.arrayBuffer();
    return new Response(body, { status: response.status, headers: response.headers });
  } finally { clearTimeout(timer); activeControllers.delete(controller); }
}

function logPermanent(entry: Record<string, unknown>): void {
  try {
    appendFileSync(HISTORY_LOG_PATH, JSON.stringify({ ts: new Date().toISOString(), callId: currentCall.id, ...entry }) + "\n");
  } catch (err) {
    console.error("[copilot] No se pudo escribir en el log permanente:", err);
  }
}

/** Busca el ejecutable de Claude CLI. */
function findClaudeBinary(): string {
  const roots = [
    process.env.LOCALAPPDATA ? join(process.env.LOCALAPPDATA, "Packages") : null,
  ].filter((p): p is string => !!p);

  for (const packagesDir of roots) {
    if (!existsSync(packagesDir)) continue;
    for (const entry of readdirSync(packagesDir)) {
      if (!entry.startsWith("Claude_")) continue;
      const codeDir = join(packagesDir, entry, "LocalCache", "Roaming", "Claude", "claude-code");
      if (!existsSync(codeDir)) continue;
      const versions = readdirSync(codeDir).sort().reverse();
      for (const version of versions) {
        const exe = join(codeDir, version, "claude.exe");
        if (existsSync(exe)) return exe;
      }
    }
  }

  if (process.env.APPDATA) {
    const codeDir = join(process.env.APPDATA, "Claude", "claude-code");
    if (existsSync(codeDir)) {
      const versions = readdirSync(codeDir).sort().reverse();
      for (const version of versions) {
        const exe = join(codeDir, version, "claude.exe");
        if (existsSync(exe)) return exe;
      }
    }
  }

  return "claude";
}

const CLAUDE_BIN = findClaudeBinary();

// Objetivo/personalidad del susurro rápido — cambia el prompt en caliente sin tocar el
// carril profundo (que siempre analiza patrones, sea cual sea el objetivo del susurro).
let COPILOT_MODE = process.env.COPILOT_MODE ?? "cierre";
const COPILOT_MODES: Record<string, { label: string; file: string }> = {
  cierre: { label: "Cierre de venta", file: "copilot.prompt.md" },
  cuenta: { label: "Cuenta activa (retención)", file: "copilot-cuenta.prompt.md" },
  entrenamiento: { label: "Entrenamiento / práctica", file: "copilot-entrenamiento.prompt.md" },
};
const VALID_MODES = Object.keys(COPILOT_MODES);
const COPILOT_SYSTEM_PROMPTS: Record<string, string> = Object.fromEntries(
  Object.entries(COPILOT_MODES).map(([id, m]) => [id, readFileSync(assetPath("src/prompts", m.file), "utf-8")])
);
// Carril profundo: usa Codex cuando el cerebro es codex; otros modos conservan Claude CLI,
// independiente de qué cerebro esté elegido para el susurro rápido — corre en paralelo, sin
// competir por latencia, así que tiene sentido aprovechar el recurso gratis acá aunque sea
// más lento. Ver runDeepAnalysis().
const COPILOT_DEEP_SYSTEM_PROMPT = readFileSync(assetPath("src/prompts/copilot-deep.prompt.md"), "utf-8");

async function readBody(req: IncomingMessage): Promise<string> {
  return new Promise((resolvePromise, reject) => {
    const chunks: Buffer[] = [];
    req.on("data", (chunk: Buffer) => chunks.push(chunk));
    req.on("end", () => resolvePromise(Buffer.concat(chunks).toString("utf-8")));
    req.on("error", reject);
  });
}

interface ClaudeCliResult {
  finalText: string;
  newSessionId: string | null;
}

/** Ejecuta Claude CLI con la sesión del usuario. */
function runClaudeCli(
  prompt: string,
  sessionId: string | null,
  systemPrompt: string,
  model: string = COPILOT_MODEL,
  signal?: AbortSignal
): Promise<ClaudeCliResult> {
  return new Promise((resolvePromise, reject) => {
    const args = [
      "--print",
      "--output-format",
      "stream-json",
      "--verbose",
      "--model",
      model,
      "--safe-mode",
    ];
    if (sessionId) args.push("--resume", sessionId);
    if (systemPrompt) args.push("--append-system-prompt", systemPrompt);
    args.push(prompt);

    const env = { ...process.env };
    delete env.ANTHROPIC_API_KEY;
    delete env.ANTHROPIC_AUTH_TOKEN;

    const proc = spawn(CLAUDE_BIN, args, { cwd: ROOT, stdio: ["ignore", "pipe", "pipe"], env });
    const stop = () => { proc.kill(); reject(new Error("Análisis cancelado o fuera de tiempo")); };
    const timer = setTimeout(stop, 45000);
    signal?.addEventListener("abort", stop, { once: true });
    proc.once("close", () => { clearTimeout(timer); signal?.removeEventListener("abort", stop); });
    proc.once("error", () => { clearTimeout(timer); signal?.removeEventListener("abort", stop); });
    if (signal?.aborted) stop();

    let buffer = "";
    let finalText = "";
    let newSessionId: string | null = null;
    let stderr = "";

    proc.stdout.on("data", (chunk: Buffer) => {
      buffer += chunk.toString("utf-8");
      let idx: number;
      while ((idx = buffer.indexOf("\n")) >= 0) {
        const line = buffer.slice(0, idx).trim();
        buffer = buffer.slice(idx + 1);
        if (!line) continue;

        let obj: Record<string, unknown>;
        try {
          obj = JSON.parse(line);
        } catch {
          continue;
        }

        if (typeof obj.session_id === "string" && !newSessionId) {
          newSessionId = obj.session_id;
        }

        if (obj.type === "assistant") {
          const message = obj.message as { content?: Array<{ type: string; text?: string }> } | undefined;
          const content = message?.content ?? [];
          for (const block of content) {
            if (block.type === "text" && block.text) finalText += block.text;
          }
        }
      }
    });

    proc.stderr.on("data", (chunk: Buffer) => {
      stderr += chunk.toString("utf-8");
    });

    proc.on("close", (code) => {
      if (code !== 0 && !finalText) {
        reject(new Error(stderr.trim() || `claude CLI salió con código ${code}`));
        return;
      }
      resolvePromise({ finalText, newSessionId });
    });

    proc.on("error", reject);
  });
}

/**
 * Rama "openrouter": una sola llamada HTTP (chat.completions) — sin proceso que lanzar ni
 * arnés que cargar, por eso es ~10x más rápida que el CLI (~1.5-2s vs ~12s). Sin thinking:
 * pedimos la frase directa. max_tokens chico porque el consejo es una oración.
 */
async function runOpenRouter(prompt: string, systemPrompt: string, model: string, signal?: AbortSignal): Promise<string> {
  if (!openrouter) {
    throw new Error("OPENROUTER_API_KEY no está definida (rama openrouter)");
  }
  // gemini-3.5-flash trae "reasoning" obligatorio (OpenRouter: "Reasoning is mandatory for
  // this endpoint and cannot be disabled" — probado, ni "effort: none" ni "low" lo evitan) y
  // esos tokens de razonamiento oculto salen del mismo max_tokens que la respuesta visible.
  // Medido en la práctica: 74, 289 y hasta 767 tokens de razonamiento para una sola frase de
  // consejo — con max_tokens bajo (80, el original), la respuesta real quedaba truncada a
  // mitad de palabra sin ningún error visible. 1024 da margen real; el costo por llamado
  // sigue siendo centavos (modelo "flash").
  //
  // Timeout explícito: sin esto, el default del SDK (10 min) significa que un solo llamado
  // colgado deja `adviceInFlight` en true para siempre — todo consejo futuro queda
  // silenciosamente bloqueado (if (adviceInFlight) return;), sin ningún error visible. 20s
  // (subido de 10s) para no cortar de golpe un llamado con mucho razonamiento de por medio.
  const resp = await openrouter.chat.completions.create(
    {
      model,
      max_tokens: 1024,
      messages: [
        { role: "system", content: systemPrompt },
        { role: "user", content: prompt },
      ],
    },
    { timeout: 12000, maxRetries: 0, signal }
  );
  return resp.choices?.[0]?.message?.content?.trim() ?? "";
}

// Ollama ofrece una API compatible con OpenAI.
const OLLAMA_BASE_URL = process.env.OLLAMA_BASE_URL ?? "http://localhost:11434";
const COPILOT_OLLAMA_MODEL = process.env.COPILOT_OLLAMA_MODEL ?? "qwen2.5:7b";
const ollama = new OpenAI({ baseURL: `${OLLAMA_BASE_URL}/v1`, apiKey: "ollama" });

async function runOllama(prompt: string, systemPrompt: string, model: string, signal?: AbortSignal): Promise<string> {
  const resp = await ollama.chat.completions.create({
    model,
    max_tokens: 700,
    messages: [
      { role: "system", content: systemPrompt },
      { role: "user", content: prompt },
    ],
  }, { timeout: 12000, maxRetries: 0, signal });
  return resp.choices?.[0]?.message?.content?.trim() ?? "";
}

/** Despacha al cerebro configurado (openrouter | cli | ollama) y devuelve el consejo. */
async function getAdvice(prompt: string, systemPrompt: string, signal?: AbortSignal, deep = false): Promise<string> {
  const provider = COPILOT_BRAIN;
  const started = Date.now();
  let model = provider;
  let text: string;
  let usage: { inputTokens?: number; outputTokens?: number } = {};
  if (provider === 'openai') {
    const inferenceEpoch=callEpoch;let first=true;
    const result = await apiBrain.run(prompt, systemPrompt, signal, deep, deep?undefined:()=>{
      if(first&&inferenceEpoch===callEpoch){first=false;sseSend({performance:{firstToken:Date.now(),requestStarted:started}});}
    });
    text = result.text; model = result.model;
    usage = { inputTokens: result.inputTokens, outputTokens: result.outputTokens };
  } else if (provider === 'codex') {
    model = (deep ? process.env.COPILOT_CODEX_DEEP_MODEL : undefined) ?? process.env.COPILOT_CODEX_MODEL ?? 'predeterminado de Codex (no verificado)';
    text = await runCodex(prompt, systemPrompt, signal, model.startsWith('predeterminado') ? undefined : model,
      deep ? Number(process.env.COPILOT_REVIEW_TIMEOUT_MS ?? '180000') : undefined);
  } else if (provider === 'cli') {
    model = deep ? COPILOT_DEEP_MODEL : COPILOT_MODEL;
    text = (await runClaudeCli(prompt, null, systemPrompt, model, signal)).finalText;
  } else if (provider === 'ollama') { model = (deep ? process.env.COPILOT_OLLAMA_DEEP_MODEL : undefined) || COPILOT_OLLAMA_MODEL; text = await runOllama(prompt, systemPrompt, model, signal); }
  else { model = (deep ? process.env.COPILOT_OR_DEEP_MODEL : undefined) || COPILOT_OR_MODEL; text = await runOpenRouter(prompt, systemPrompt, model, signal); }
  lastInference = { provider, model, completedAt: Date.now(), responseMs: Date.now() - started, ...usage };
  sseSend({ inference: lastInference });
  return text;
}

async function synthesize(text: string): Promise<string | null> {
  try {
    const res = await callFetch(TTS_URL + "/", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ text }),
    });
    if (!res.ok) {
      console.error(`[copilot] Kokoro respondió ${res.status} para: "${text.slice(0, 60)}..."`);
      return null;
    }
    const buf = Buffer.from(await res.arrayBuffer());
    return buf.toString("base64");
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    console.error(`[copilot] No se pudo sintetizar (¿está corriendo "python services/tts.py"?): ${msg}`);
    return null;
  }
}

interface TranscriptEntry {
  speaker: string;
  text: string;
  ts: number;
}

// Estado en memoria de un solo usuario/llamada a la vez — coherente con el resto de la app
// (un solo el usuario, una sola llamada activa). "Nueva llamada" (POST /reset) lo limpia todo.
let transcriptBuffer: TranscriptEntry[] = currentCall.transcript;
const eventClients = new CopilotEvents();
let debounceTimer: NodeJS.Timeout | null = null;
let adviceInFlight = false;
let advicePending = false;
let transcriptVersion = 0;
let lastAdviceVersion = -1;
let lastSpokenWarning = "";
let lastSpokenAt = 0;

// Etiqueta manual del canal cliente para la llamada actual.
let clientLabelOverride: string | null = currentCall.clientLabel;

// Contexto libre que el usuario escribe antes/durante la llamada (quién es, en qué va el trato,
// qué se habló antes) — sin esto, tanto el susurro rápido como el análisis profundo solo ven
// la transcripción en vivo, sin ningún antecedente. Se manda como prefijo en cada prompt. Se
// limpia con "Nueva llamada".
let callContext = agendaCallContext(reviewStore.load(currentCall.id).agenda, currentCall.context);
function syncAgendaContext(id: string): void {
  if (id !== currentCall.id) return;
  callContext = agendaCallContext(reviewStore.load(id).agenda, callContext);
  saveCall();
  sseSend({ callId: id, context: callContext, contextFromAgenda: !!reviewStore.load(id).agenda });
}

function contextPrefix(): string {
  return adviceContextPrefix(callContext,reviewStore.load(currentCall.id).coverage,JSON.stringify(currentCall.previousMemory),currentCall.previousTranscript,JSON.stringify(currentCall.memory),String(JSON.stringify(currentCall.support)));
}

function sseSend(payload: Record<string, unknown>): void { eventClients.send(payload); }

// Transcripción por canal, mediante Whisper local o Realtime.
let transcriptionMode = process.env.COPILOT_TRANSCRIPTION === 'realtime' ? 'realtime' : 'whisper';
let lastTranscriptTiming: {captureEnd:number;transcriptAvailable:number}|null=null;
const realtimeAPI = new RealtimeTranscriptionAPI(() => currentCall.id, value => {
  const id='realtime:'+value.itemId;
  const snapshot=reviewStore.load(currentCall.id);
  if(snapshot.processedChunks.includes(id))return;
  const speaker=value.channel==='yo'?'yo':(clientLabelOverride??'Canal cliente (identidad no verificada)');
  if(value.text.trim()) {
    transcriptBuffer.push({speaker,text:value.text,ts:value.captureStart});
    transcriptBuffer.sort((a,b)=>a.ts-b.ts);
    reviewStore.append(currentCall.id,{speaker,text:value.text,ts:value.captureStart});
    logPermanent({type:'transcript',source:'realtime',itemId:value.itemId,speaker,text:value.text});
    transcriptVersion++;lastCaptureAt=Date.now();lastTranscriptTiming={captureEnd:value.captureEnd,transcriptAvailable:value.transcriptAvailable};saveCall();
    sseSend({transcriptSegments:[{speaker,text:value.text,start:0,end:0}],performance:lastTranscriptTiming});scheduleAutoAdvice();
  }
  const latest=reviewStore.load(currentCall.id);latest.processedChunks.push(id);reviewStore.save(latest);
});
const CHUNK_MS = Math.max(1500, parseInt(process.env.COPILOT_CHUNK_MS ?? "2500", 10));

function buildContextText(): string {
  const cutoff = Date.now() - CONTEXT_WINDOW_MS;
  return contextEntryIndexes(transcriptBuffer.map(e=>e.ts),cutoff,lastDeepRunAt)
    .map(index=>transcriptBuffer[index])
    .map((e) => (e.speaker && e.speaker !== "mezcla" ? `${e.speaker.toUpperCase()}: ${e.text}` : e.text))
    .join("\n");
}

async function runAdvice(manual: boolean, question = ""): Promise<void> {
  if (adviceInFlight) { advicePending = true; return; }
  if (!manual && (!automaticAdvice || transcriptVersion === lastAdviceVersion)) return;
  if (!manual) lastAutoAdviceAt = Date.now();
  const epoch = callEpoch;
  const version = transcriptVersion;
  const timingSnapshot = lastTranscriptTiming ? { ...lastTranscriptTiming } : null;
  const controller = new AbortController();
  activeControllers.add(controller);
  adviceInFlight = true;
  try {
    const contextText = buildContextText();
    if (!contextText.trim() && !currentCall.memory.summary && !callContext.trim()) return;

    const prompt = advicePrompt(contextPrefix(),contextText,question,manual);

    // Cada consejo es una llamada independiente (stateless): todo el contexto que el modelo
    // necesita ya va en el prompt (los últimos ~90s de transcripción). El historial completo
    // persiste aparte en copilot-history.jsonl. El cerebro (openrouter | cli) lo decide
    // COPILOT_BRAIN; el objetivo/personalidad del susurro lo decide COPILOT_MODE.
    const started = Date.now();
    sseSend({performance:{requestStarted:started,transcriptVersion:version}});
    const finalText = await getAdvice(prompt, COPILOT_SYSTEM_PROMPTS[COPILOT_MODE] + SUPPORT_CONTRACT + "\nEvalúa la pauta, memoria y acuerdos acumulados de toda la conversación. No aconsejes sobre una frase aislada ni repitas preguntas ya resueltas. Los parciales no son acuerdos confirmados.", controller.signal);
    if (epoch !== callEpoch) return;
    if(!manual&&version!==transcriptVersion&&Date.now()-started<3000){advicePending=true;return;}
    lastAdviceVersion = version;
    const support = parseSupport(finalText);
    if (!support) return; // Keep useful written support visible during silence.
    if (!manual && JSON.stringify(support) === JSON.stringify(currentCall.support)) return;
    currentCall.support = support;
    saveCall();
    const advice = support.focus || support.question || support.warning || support.objection;
    logPermanent({ type: "support", manual, support });
    // The panel arrives BEFORE synthesis. Ordinary support never waits for TTS.
    sseSend({ advice, support, manual, responseMs: Date.now() - started, adviceAt: Date.now(),
      performance: { captureEnd:timingSnapshot?.captureEnd, transcriptAvailable:timingSnapshot?.transcriptAvailable, requestStarted:started, adviceComplete:Date.now(), transcriptVersion:version },
      contextAgeMs: transcriptBuffer.length ? Date.now() - transcriptBuffer[transcriptBuffer.length - 1].ts : null, inference: lastInference });
    if (audioPolicy === "critical" && support.critical && support.say &&
        support.warning !== lastSpokenWarning && Date.now() - lastSpokenAt > 30000) {
      lastSpokenWarning = support.warning;
      lastSpokenAt = Date.now();
      void synthesize(support.say).then((audio) => {
        if (epoch === callEpoch && audioPolicy === "critical" &&
            currentCall.support?.warning === support.warning && audio) sseSend({ audio, critical: true });
      });
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    console.error("[copilot] Error en runAdvice:", msg);
    if (epoch === callEpoch) sseSend({ error: msg });
  } finally {
    activeControllers.delete(controller);
    if (epoch === callEpoch) {
      adviceInFlight = false;
      if (advicePending) { advicePending = false; scheduleAutoAdvice(); }
    }
  }
}

function scheduleAutoAdvice(): void {
  if (debounceTimer) clearTimeout(debounceTimer);
  debounceTimer = setTimeout(() => {
    void runAdvice(false);
  }, Math.max(AUTO_DEBOUNCE_MS, AUTO_MIN_INTERVAL_MS - (Date.now() - lastAutoAdviceAt)));
}

// --- Carril de análisis profundo (lectura estratégica, en paralelo al susurro rápido) ---
let deepInFlight = false;
let lastCaptureAt = 0;
let lastDeepRunAt = 0; // ts del transcriptBuffer entry más nuevo ya considerado

function buildDeepContextText(): string {
  // Keep the recent transcript plus any unsummarized material. Earlier facts are supplied
  // separately by contextPrefix; they no longer disappear at a six-minute cutoff.
  return transcriptBuffer
    .map((e) => (e.speaker && e.speaker !== "mezcla" ? `${e.speaker.toUpperCase()}: ${e.text}` : e.text))
    .join("\n");
}

async function runDeepAnalysis(manual: boolean): Promise<void> {
  if (deepInFlight || (!manual && (!automaticMemory || !lastCaptureAt || Date.now()-lastCaptureAt>180000))) return;
  const epoch = callEpoch;
  const controller = new AbortController();
  activeControllers.add(controller);
  deepInFlight = true;
  try {
    const newestTs = transcriptBuffer.length ? transcriptBuffer[transcriptBuffer.length - 1].ts : 0;
    const contextText = buildDeepContextText();
    if (!contextText.trim()) return;
    // Auto: no repetir el análisis si no hay nada nuevo desde la última lectura. Manual
    // (push-to-talk de análisis) siempre corre, aunque no haya nada nuevo.
    if (!manual && newestTs <= lastDeepRunAt) return;
    if (!manual && transcriptBuffer.filter(e => e.ts > lastDeepRunAt).reduce((n, e) => n + e.text.length, 0) < DEEP_MIN_NEW_CHARS) return;

    const prompt =
      contextPrefix() +
      (manual
        ? `[PREGUNTA DIRECTA DE USUARIO] Dame tu lectura de fondo de la llamada hasta ahora.\n\nTranscripción completa:\n${contextText}`
        : `Transcripción completa de la llamada hasta ahora:\n${contextText}\n\nSi hay un patrón o lectura de fondo que valga la pena, dámela. Si no hay nada nuevo desde la última vez, responde solo con "${SILENCE_SENTINEL}".`);

    // Siempre CLI (suscripción gratis) — ver comentario en COPILOT_DEEP_SYSTEM_PROMPT.
    const finalText = await getAdvice(prompt, COPILOT_DEEP_SYSTEM_PROMPT + MEMORY_CONTRACT, controller.signal, true);
    if (epoch !== callEpoch) return;
    const analysis = parseAnalysis(finalText);
    if (!analysis) throw new Error("El análisis no devolvió una memoria válida; se conserva la anterior");
    lastDeepRunAt = newestTs;
    currentCall.memory = analysis.memory;
    saveCall();
    logPermanent({ type: "memory", manual, ...analysis });
    sseSend({ memory: analysis.memory, deepInsight: analysis.insight });
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    console.error("[copilot] Error en runDeepAnalysis:", msg);
    if (epoch === callEpoch) sseSend({ error: "No se pudo actualizar la memoria: " + msg });
  } finally {
    activeControllers.delete(controller);
    if (epoch === callEpoch) deepInFlight = false;
  }
}

// Corre siempre en segundo plano; runDeepAnalysis() se auto-descarta si no hay transcripción
// o no hay nada nuevo, así que no cuesta nada mientras no hay llamada activa.
setInterval(() => {
  void runDeepAnalysis(false);
}, DEEP_INTERVAL_MS);

function handlePushToTalk(_req: IncomingMessage, res: ServerResponse): void {
  if (debounceTimer) clearTimeout(debounceTimer);
  if (adviceInFlight) {
    res.writeHead(429, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: "Ya hay un consejo en curso" }));
    return;
  }
  void runAdvice(true);
  res.writeHead(202);
  res.end();
}

async function handleAsk(req: IncomingMessage, res: ServerResponse): Promise<void> {
  try {
    const { question } = JSON.parse(await readBody(req)) as { question?: unknown };
    if (typeof question !== "string" || !question.trim() || question.length > 1000) {
      res.writeHead(400); res.end("Escribe una consulta de hasta 1000 caracteres"); return;
    }
    if (adviceInFlight) { res.writeHead(429); res.end("Hay una respuesta en curso; vuelve a intentarlo"); return; }
    if (!transcriptBuffer.length && !currentCall.memory.summary && !callContext.trim()) {
      res.writeHead(400); res.end("Agrega contexto o comienza la llamada primero"); return;
    }
    if (debounceTimer) clearTimeout(debounceTimer);
    void runAdvice(true, question.trim());
    res.writeHead(202); res.end();
  } catch { res.writeHead(400); res.end("Consulta inválida"); }
}

async function handleAudioPolicy(req: IncomingMessage, res: ServerResponse): Promise<void> {
  try {
    const { policy } = JSON.parse(await readBody(req)) as { policy?: string };
    if (policy !== "critical" && policy !== "off") { res.writeHead(400); res.end(); return; }
    audioPolicy = policy;
    sseSend({ audioPolicy });
    res.writeHead(200); res.end();
  } catch { res.writeHead(400); res.end(); }
}

async function handleClient(req: IncomingMessage, res: ServerResponse): Promise<void> {
  try {
    const { key } = JSON.parse(await readBody(req)) as { key?: unknown };
    if (typeof key !== "string" || key.length > 200) { res.writeHead(400); res.end("Cliente inválido"); return; }
    if (transcriptBuffer.length && key.trim() !== currentCall.clientKey) {
      res.writeHead(409); res.end("Inicia una llamada nueva antes de cambiar de cliente"); return;
    }
    const previous = store.loadClient(key.trim());
    currentCall.clientKey = key.trim();
    currentCall.previousMemory = previous;
    currentCall.previousTranscript = store.loadClientTranscript(key.trim());
    const result=reviewStore.auto(currentCall.id, currentCall.clientKey);
    if(result.loaded)syncAgendaContext(currentCall.id);
    saveCall();
    sseSend({ clientKey: currentCall.clientKey, previousMemory: previous });
    const agenda=reviewStore.load(currentCall.id).agenda;
    res.writeHead(200,{"Content-Type":"application/json"}); res.end(JSON.stringify({...result,hasAgenda:!!agenda}));
  } catch { res.writeHead(500); res.end("No se pudo recuperar la memoria del cliente"); }
}

function handleDeepAnalysis(_req: IncomingMessage, res: ServerResponse): void {
  if (deepInFlight) {
    res.writeHead(429, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: "Ya hay un análisis profundo en curso" }));
    return;
  }
  void runDeepAnalysis(true);
  res.writeHead(202);
  res.end();
}

function handleReset(_req: IncomingMessage, res: ServerResponse): void {
  // "Nueva llamada": limpia solo el contexto de trabajo en vivo (buffer en memoria). Como el
  // consejo es stateless (sin --resume), no hay sesión de Claude que resetear. El log
  // permanente (copilot-history.jsonl) no se toca.
  if (debounceTimer) clearTimeout(debounceTimer);
  saveCall();
  try { store.archive(currentCall); }
  catch { res.writeHead(500); res.end("No se pudo archivar la llamada; se conserva"); return; }
  reviewAPI.cancel(currentCall.id);
  audioPolicy="off";
  callEpoch++;
  for (const controller of activeControllers) controller.abort();
  activeControllers.clear();
  adviceInFlight = false;
  advicePending = false;
  deepInFlight = false;
  transcriptVersion = 0;
  lastTranscriptTiming = null;
  lastAdviceVersion = -1;
  lastSpokenWarning = "";
  lastSpokenAt = 0;
  currentCall = newCall();
  transcriptBuffer = [];
  lastDeepRunAt = 0;
  clientLabelOverride = null;
  callContext = "";
  saveCall();
  sseSend({ reset: true, callId: currentCall.id, memory: currentCall.memory, context:'', contextFromAgenda:false });
  res.writeHead(200, { "Content-Type": "application/json" });
  res.end(JSON.stringify({ ok: true }));
}

/** POST /label-client {name} — nombra manualmente el canal "cliente" para esta llamada.
 * name vacío limpia el override y vuelve a "Desconocido" para lo no identificado. */
async function handleSetClientLabel(req: IncomingMessage, res: ServerResponse): Promise<void> {
  try {
    const raw = await readBody(req);
    const { name } = JSON.parse(raw) as { name?: string };
    clientLabelOverride = name && name.trim() ? name.trim() : null;
    saveCall();
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ ok: true, current: clientLabelOverride }));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.writeHead(400, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: msg }));
  }
}

/** GET /context — devuelve el contexto actual (para repoblar el textarea al recargar). */
async function handleGetContext(_req: IncomingMessage, res: ServerResponse): Promise<void> {
  res.writeHead(200, { "Content-Type": "application/json" });
  res.end(JSON.stringify({ context: callContext, contextFromAgenda: !!reviewStore.load(currentCall.id).agenda }));
}

/** POST /context {text} — guarda el contexto libre de la llamada (quién es, en qué va el
 * trato, etc.), que se manda como prefijo en cada prompt de consejo/análisis. */
async function handleSetContext(req: IncomingMessage, res: ServerResponse): Promise<void> {
  try {
    const raw = await readBody(req);
    const { text } = JSON.parse(raw) as { text?: string };
    if (reviewStore.load(currentCall.id).agenda) throw new Error("El contexto viene de la pauta. Edita y guarda una versión de la pauta para cambiarlo.");
    if (text !== undefined && typeof text !== "string") throw new Error("Contexto inválido");
    callContext = text ?? "";
    saveCall();
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ ok: true }));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.writeHead(400, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: msg }));
  }
}

interface TranscriptSegment {
  start: number;
  end: number;
  text: string;
  speaker: string | null;
}

/** Transcribe un fragmento de un canal conocido. */
async function handleTranscribeChunk(req: IncomingMessage, res: ServerResponse): Promise<void> {
  if(transcriptionMode!=="whisper"){res.writeHead(409);res.end("Modo realtime activo; no se duplicó por Whisper");return;}
  const epoch = callEpoch;
  try {
    const raw = await readBody(req);
    const { audio, chunkStartMs, speaker: fallbackSpeaker, callId, id: chunkId } = JSON.parse(raw) as {
      audio?: string;
      chunkStartMs?: number;
      speaker?: string;
      callId?: string;
      id?: string;
    };
    if (callId !== currentCall.id) { res.writeHead(409); res.end("Llamada anterior"); return; }
    if (chunkId && (typeof chunkId !== 'string' || chunkId.length > 100)) { res.writeHead(400); res.end(); return; }
    if (chunkId && reviewStore.load(currentCall.id).processedChunks.includes(chunkId)) { res.writeHead(204); res.end(); return; }
    if (!audio || typeof chunkStartMs !== "number" || !Number.isFinite(chunkStartMs)) {
      res.writeHead(400, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ error: "Falta 'audio' o 'chunkStartMs'" }));
      return;
    }

    if (fallbackSpeaker !== "yo" && fallbackSpeaker !== "cliente") { res.writeHead(400); res.end("Canal inválido"); return; }
    const diarizeRes = await callFetch(`${DIARIZE_URL}/transcribe`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ audio }),
    });
    if (epoch !== callEpoch) { res.writeHead(409); res.end(); return; }
    if (!diarizeRes.ok) {
      // El fetch de /transcribe-chunk del lado del cliente es fire-and-forget (no revisa la
      // respuesta) — sin esto, un fallo acá quedaba completamente invisible: permisos
      // concedidos, captura corriendo, pero nunca aparecía nada en la transcripción y no
      // había ninguna pista de por qué. La única vía visible al usuario es el SSE de /events.
      const errBody = await diarizeRes.text().catch(() => "");
      console.error(`[copilot] servicio de transcripción respondió ${diarizeRes.status}: ${errBody.slice(0, 300)}`);
      sseSend({ error: `No se pudo transcribir (servicio de transcripción ${diarizeRes.status}): ${errBody.slice(0, 200)}` });
      res.writeHead(204);
      res.end();
      return;
    }

    const result = (await diarizeRes.json()) as { transcript_segments?: TranscriptSegment[] };
    const segments = result.transcript_segments ?? [];

    // Mantiene el canal y la etiqueta manual si el servicio no identifica al hablante.
    if (chunkId && reviewStore.load(currentCall.id).processedChunks.includes(chunkId)) { res.writeHead(204); res.end(); return; }
    const resolvedSegments = segments.map((seg) => {
      const isMatched = seg.speaker && !/^SPEAKER_\d+$/.test(seg.speaker);
      const speaker = isMatched
        ? seg.speaker!
        : fallbackSpeaker === "cliente"
          ? (clientLabelOverride ?? "Desconocido")
          : (fallbackSpeaker ?? "mezcla");
      return { ...seg, speaker };
    });

    for (const seg of resolvedSegments) {
      const ts = chunkStartMs + seg.start * 1000;
      transcriptBuffer.push({ speaker: seg.speaker!, text: seg.text, ts });
      reviewStore.append(currentCall.id, { speaker: seg.speaker!, text: seg.text, ts });
      logPermanent({ type: "transcript", speaker: seg.speaker, text: seg.text });
    }

    if (resolvedSegments.length > 0) {
      lastCaptureAt = Date.now();
      transcriptBuffer.sort((a, b) => a.ts - b.ts);
      // Never drop unsummarized material. Older facts live in structured memory.
      const cutoff = Math.min(lastDeepRunAt, Date.now() - CONTEXT_WINDOW_MS * 4);
      transcriptBuffer = transcriptBuffer.filter((e) => e.ts >= cutoff);
      transcriptVersion++;
      saveCall();
      sseSend({ transcriptSegments: resolvedSegments });
      scheduleAutoAdvice();
    }

    if (chunkId) { const snapshot=reviewStore.load(currentCall.id); snapshot.processedChunks.push(chunkId); reviewStore.save(snapshot); }
    res.writeHead(204);
    res.end();
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    console.error("[copilot] Error en handleTranscribeChunk:", msg);
    if (epoch === callEpoch) sseSend({ error: `No se pudo transcribir: ${msg}` });
    res.writeHead(502, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: msg }));
  }
}

function handleEvents(req: IncomingMessage, res: ServerResponse): void {
  res.writeHead(200, {
    "Content-Type": "text/event-stream",
    "Cache-Control": "no-cache",
    Connection: "keep-alive",
  });
  res.write(": conectado\n\n");
  const removeClient = eventClients.add(res);
  eventClients.send({ state: true, callId: currentCall.id, memory: currentCall.memory,
    support: currentCall.support, audioPolicy, chunkMs: CHUNK_MS, context: callContext, contextFromAgenda: !!reviewStore.load(currentCall.id).agenda,
    transcriptSegments: transcriptBuffer.slice(-100), clientKey: currentCall.clientKey, previousMemory: currentCall.previousMemory, inference: lastInference }, res);
  const heartbeat = setInterval(() => { if (!res.destroyed) res.write(": heartbeat\n\n"); }, 15000);
  req.on("close", () => { clearInterval(heartbeat); removeClient(); });
}

/** Comprueba la disponibilidad del servicio y las dependencias activas. */
async function handleHealth(_req: IncomingMessage, res: ServerResponse): Promise<void> {
  const reachable = async (url: string): Promise<boolean> => {
    try {
      // Cualquier respuesta HTTP (incluso 404/405) significa que el servicio está vivo;
      // solo un fallo de conexión (proceso caído) lanza excepción.
      await fetch(url, { signal: AbortSignal.timeout(2500) });
      return true;
    } catch {
      return false;
    }
  };
  const [diarize, kokoro] = await Promise.all([
    reachable(`${DIARIZE_URL}/health`),
    reachable(`${TTS_URL}/`),
  ]);
  const brainReady =
    COPILOT_BRAIN === "openai" ? apiBrain.configured : COPILOT_BRAIN === "codex" ? await codexChatGPTStatus() : COPILOT_BRAIN === "cli"
      ? true
      : COPILOT_BRAIN === "ollama"
        ? await reachable(`${OLLAMA_BASE_URL}/api/tags`)
        : !!openrouter;
  const transcriptionReady=transcriptionMode==='realtime'?!!process.env.OPENAI_API_KEY:diarize;
  const ok = transcriptionReady && (audioPolicy==='off'||kokoro) && brainReady;
  res.writeHead(ok ? 200 : 503, { "Content-Type": "application/json" });
  res.end(
    JSON.stringify({
      status: ok ? "ok" : "degraded",
      copilot: "up",
      diarize: diarize ? "up" : "down",
      kokoro: kokoro ? "up" : "down",
      brain: COPILOT_BRAIN,
      brainReady, transcriptionMode, transcriptionReady,
      readiness: "Configuración/sesión y servicios accesibles; no valida inferencia ni saldo",
      configuredModel: COPILOT_BRAIN==='openai'?apiBrain.model:COPILOT_BRAIN==='codex'?(process.env.COPILOT_CODEX_MODEL??'Predeterminado de Codex; no verificado'):null,
      lastInference,
      automaticAdvice, automaticMemory,
    })
  );
}

/** GET /brain — cerebro actual + opciones disponibles, para pintar el selector en la página. */
async function handleGetBrain(_req: IncomingMessage, res: ServerResponse): Promise<void> {
  const ollamaUp = await (async () => {
    try {
      const response = await fetch(`${OLLAMA_BASE_URL}/api/tags`, { signal: AbortSignal.timeout(2000) });
      return response.ok;
    } catch {
      return false;
    }
  })();
  res.writeHead(200, { "Content-Type": "application/json" });
  res.end(
    JSON.stringify({
      current: COPILOT_BRAIN,
      automaticAdvice, automaticMemory, lastInference,
      options: [
        { id: "openai", label: `OpenAI API (${apiBrain.model})`, note: "Facturación por tokens, independiente de ChatGPT. Requiere clave en el servidor.", available: apiBrain.configured },
        { id: "codex", label: "ChatGPT suscripción (Codex)", note: "Consume límites de ChatGPT; sin API facturada. Consejos y análisis usan Codex.", available: await codexChatGPTStatus() },
        { id: "openrouter", label: `OpenRouter (${COPILOT_OR_MODEL})`, note: "El costo y la disponibilidad dependen del modelo", available: !!openrouter },
        { id: "cli", label: `Claude suscripción (${COPILOT_MODEL})`, note: "Consume límites de Claude", available: true },
        { id: "ollama", label: `Local (${COPILOT_OLLAMA_MODEL})`, note: ollamaUp ? "Servidor accesible; modelo no verificado" : "Inicia Ollama y descarga el modelo elegido", available: ollamaUp },
      ],
    })
  );
}

/** POST /brain {brain} — cambia el cerebro en caliente, sin reiniciar el proceso. */
async function handleSetBrain(req: IncomingMessage, res: ServerResponse): Promise<void> {
  try {
    const raw = await readBody(req);
    const { brain, autoAdvice, autoMemory } = JSON.parse(raw) as { brain?: string; autoAdvice?: boolean; autoMemory?: boolean };
    if (brain === 'openai' && !apiBrain.configured) throw new Error('Configura OPENAI_API_KEY en el servidor antes de seleccionar OpenAI API.');
    if (activeControllers.size || reviewAPI.isRunning) throw new Error('Espera a que termine la respuesta antes de cambiar proveedor.');
    if (!brain || !VALID_BRAINS.includes(brain)) {
      res.writeHead(400, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ error: `brain inválido. Válidos: ${VALID_BRAINS.join(", ")}` }));
      return;
    }
    if (brain === "codex" && !await codexChatGPTStatus()) throw new Error("Inicia sesión con ChatGPT mediante codex login.");
    COPILOT_BRAIN = brain;
    if (typeof autoAdvice === "boolean") automaticAdvice = autoAdvice;
    if (typeof autoMemory === "boolean") automaticMemory = autoMemory;
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ ok: true, current: COPILOT_BRAIN }));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.writeHead(400, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: msg }));
  }
}

/** GET /mode — lista los objetivos/personalidad disponibles para el susurro rápido. */
async function handleGetMode(_req: IncomingMessage, res: ServerResponse): Promise<void> {
  res.writeHead(200, { "Content-Type": "application/json" });
  res.end(
    JSON.stringify({
      current: COPILOT_MODE,
      options: VALID_MODES.map((id) => ({ id, label: COPILOT_MODES[id].label })),
    })
  );
}

/** POST /mode {mode} — cambia el objetivo del susurro en caliente, sin reiniciar el proceso. */
async function handleSetMode(req: IncomingMessage, res: ServerResponse): Promise<void> {
  try {
    const raw = await readBody(req);
    const { mode } = JSON.parse(raw) as { mode?: string };
    if (!mode || !VALID_MODES.includes(mode)) {
      res.writeHead(400, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ error: `mode inválido. Válidos: ${VALID_MODES.join(", ")}` }));
      return;
    }
    COPILOT_MODE = mode;
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ ok: true, current: COPILOT_MODE }));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    res.writeHead(400, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: msg }));
  }
}

/** Página del copiloto. `?speaker=cliente` la pone en modo solo-escucha (sin salida de audio). */
function renderCopilotPage(): string {
  return `<!DOCTYPE html>
<html lang="es">
<head>
<meta charset="UTF-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>Claw — Copiloto de llamada</title>
<style>
  :root {
    --cyan: #00f0ff;
    --magenta: #ff2fd0;
    --mint: #6dffb8;
    --blue: #9ac8ff;
    --bg0: #05060a;
    --panel-bg: rgba(12, 16, 24, 0.55);
  }
  * { box-sizing: border-box; }
  body {
    font-family: "Cascadia Code", "SF Mono", Consolas, "Courier New", monospace;
    background:
      radial-gradient(ellipse 80% 50% at 50% -10%, rgba(0, 240, 255, 0.08), transparent),
      repeating-linear-gradient(0deg, rgba(255,255,255,0.025) 0px, rgba(255,255,255,0.025) 1px, transparent 1px, transparent 28px),
      repeating-linear-gradient(90deg, rgba(255,255,255,0.025) 0px, rgba(255,255,255,0.025) 1px, transparent 1px, transparent 28px),
      var(--bg0);
    color: #d8e6ee;
    display: flex;
    flex-direction: column;
    align-items: center;
    min-height: 100vh;
    margin: 0;
    text-align: center;
    padding: 20px;
  }
  h1 {
    font-size: 1.3em;
    margin-bottom: 4px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: #eafcff;
    text-shadow: 0 0 8px rgba(0, 240, 255, 0.6), 0 0 24px rgba(0, 240, 255, 0.25);
  }
  #status {
    font-size: 0.95em;
    color: var(--cyan);
    margin-bottom: 10px;
    min-height: 1.4em;
    letter-spacing: 0.05em;
    text-transform: uppercase;
  }
  #voiceViz { display: block; margin: 4px auto 16px; border-radius: 12px; background: rgba(0,0,0,0.35); border: 1px solid rgba(0, 240, 255, 0.2); box-shadow: 0 0 20px rgba(0, 240, 255, 0.08) inset; }
  .row { display: flex; gap: 10px; align-items: center; margin-bottom: 14px; flex-wrap: wrap; justify-content: center; }
  #toggle, #audioToggle, #ptt, #resetBtn, #deepBtn {
    font-size: 0.95em;
    padding: 11px 20px;
    border-radius: 999px;
    border: 1px solid currentColor;
    cursor: pointer;
    background: rgba(0,0,0,0.3);
    letter-spacing: 0.03em;
    transition: box-shadow 0.15s, background 0.15s;
  }
  #toggle { color: var(--cyan); box-shadow: 0 0 10px rgba(0, 240, 255, 0.15); }
  #toggle:hover { box-shadow: 0 0 18px rgba(0, 240, 255, 0.4); }
  #toggle.on { color: #ff4a6a; background: rgba(255, 74, 106, 0.12); box-shadow: 0 0 18px rgba(255, 74, 106, 0.35); }
  #audioToggle { color: var(--cyan); box-shadow: 0 0 10px rgba(0, 240, 255, 0.15); }
  #audioToggle:hover { box-shadow: 0 0 18px rgba(0, 240, 255, 0.4); }
  #audioToggle.off { color: #888; box-shadow: none; }
  #ptt { color: var(--mint); box-shadow: 0 0 10px rgba(109, 255, 184, 0.15); }
  #ptt:hover { box-shadow: 0 0 18px rgba(109, 255, 184, 0.4); }
  #deepBtn { color: var(--blue); box-shadow: 0 0 10px rgba(154, 200, 255, 0.15); }
  #deepBtn:hover { box-shadow: 0 0 18px rgba(154, 200, 255, 0.4); }
  #resetBtn { color: #888; }
  #resetBtn:hover { color: #ccc; box-shadow: 0 0 12px rgba(255,255,255,0.15); }
  select, input[type=text] {
    background: rgba(0,0,0,0.4); color: #d8e6ee; border: 1px solid rgba(0, 240, 255, 0.25);
    border-radius: 6px; padding: 8px; font-size: 0.9em; font-family: inherit;
  }
  #labelPanel, #contextPanel, #adviceCard, #panels .panel { border: 1px solid rgba(0, 240, 255, 0.15); border-radius: 12px; padding: 14px; max-width: 640px; width: 100%; box-sizing: border-box; background: var(--panel-bg); backdrop-filter: blur(6px); box-shadow: 0 0 20px rgba(0,0,0,0.3); }
  #labelPanel, #contextPanel, #adviceCard { margin-bottom: 16px; }
  #labelPanel .label, #contextPanel .label, .panel .label { font-size: 0.75em; color: var(--cyan); text-transform: uppercase; letter-spacing: 0.1em; margin-bottom: 8px; opacity: 0.85; }
  /* Consejo es lo único que importa de un vistazo durante la llamada — mucho más grande y
     con glow propio, no un panel más entre cuatro iguales. */
  #adviceCard { max-width: 680px; border-color: rgba(109, 255, 184, 0.35); box-shadow: 0 0 28px rgba(109, 255, 184, 0.12); }
  #adviceCard .label { color: var(--mint); }
  /* Layout de dos columnas: configuración fija a un costado, contenido de la llamada al
     centro — nada se oculta, solo deja de competir por el mismo espacio vertical. */
  .layout { display: flex; flex-direction: row; align-items: flex-start; gap: 24px; max-width: 1100px; width: 100%; text-align: left; }
  #sidebar {
    flex: 0 0 300px; max-width: 300px; box-sizing: border-box;
    border: 1px solid rgba(0, 240, 255, 0.12); border-radius: 12px;
    background: rgba(0,0,0,0.2); padding: 16px;
    position: sticky; top: 20px; max-height: calc(100vh - 40px); overflow-y: auto;
  }
  .sidebarLabel { font-size: 0.85em; color: var(--cyan); text-transform: uppercase; letter-spacing: 0.08em; margin-bottom: 14px; }
  #mainCol { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: center; text-align: center; }
  @media (max-width: 900px) {
    .layout { flex-direction: column; }
    #sidebar { position: static; max-width: 100%; width: 100%; max-height: none; }
  }
  #contextInput {
    width: 100%; min-height: 70px; resize: vertical; box-sizing: border-box;
    background: rgba(0,0,0,0.4); color: #d8e6ee; border: 1px solid rgba(0, 240, 255, 0.25);
    border-radius: 6px; padding: 8px; font-size: 0.9em; font-family: inherit;
  }
  #panels { max-width: 640px; width: 100%; text-align: left; display: flex; flex-direction: column; gap: 14px; }
  .panel .content { font-size: 1.05em; white-space: pre-wrap; }
  #advice { font-size: 1.3em; color: var(--mint); min-height: 1.6em; text-shadow: 0 0 10px rgba(109, 255, 184, 0.35); }
  #deepInsight { font-size: 1.05em; color: var(--blue); min-height: 1.4em; }
  #transcript { font-size: 0.9em; color: #889; max-height: 200px; overflow-y: auto; border-top: 1px solid rgba(0, 240, 255, 0.12); padding-top: 8px; }
  #adviceLog { font-size: 0.9em; max-height: 220px; overflow-y: auto; border-top: 1px solid rgba(0, 240, 255, 0.12); padding-top: 8px; }
  #adviceLog .entry { margin-bottom: 6px; }
  #adviceLog .time { color: #666; margin-right: 6px; }
  #adviceLog .tag { margin-right: 4px; }
  #adviceLog .fast { color: var(--mint); }
  #adviceLog .deep { color: var(--blue); }
  #error { color: #ff6a6a; margin-top: 12px; }
  .supportGrid { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; margin-top: 14px; text-align: left; }
  .supportGrid section { border-top: 1px solid #28333f; padding-top: 8px; }
  .supportGrid h3 { font-size: 0.8em; color: var(--blue); margin: 0 0 6px; }
  .supportGrid p { margin: 0; white-space: pre-wrap; font-size: 0.95em; }
  #warningText { color: #ffc47d; }
  #askForm { display: flex; gap: 8px; width: 100%; margin-bottom: 16px; }
  #askInput { flex: 1; min-width: 0; }
  #memoryPanel ul { padding-left: 20px; font-size: 0.9em; }
  #memoryPanel h3 { color: var(--blue); font-size: 0.85em; margin-bottom: 4px; }
  #latency { font-size: 0.75em; color: #889; margin-top: 8px; }
  @media (max-width: 600px) { .supportGrid { grid-template-columns: 1fr; } }
  .hint { font-size: 0.8em; color: #667; max-width: 480px; }
</style>
</head>
<body>
  <h1>🦾 Claw — Copiloto de llamada</h1>
  <div class="layout">
    <aside id="sidebar">
      <div class="sidebarLabel">⚙️ Configuración</div>
      <p><a href="/settings">Configurar proveedores y modelos</a></p>

      <div class="row" id="outputRow">
        <label for="outDevice">Audífono para alertas críticas:</label>
        <select id="outDevice"></select>
      </div>
      <div class="row" id="brainRow">
        <label for="transcriptionSelect">Transcripción:</label><select id="transcriptionSelect"><option value="whisper">Whisper local</option><option value="realtime">API continua (pagada)</option></select><span id="transcriptionStatus"></span>
        <p id="realtimePartial-yo" aria-live="polite"></p><p id="realtimePartial-cliente" aria-live="polite"></p>
        <label for="brainSelect">Cerebro:</label>
        <select id="brainSelect"></select>
        <span id="brainStatus" class="hint" style="margin:0;"></span>
      </div>
      <div class="row">
        <label><input type="checkbox" id="autoAdvice" checked> Consejos automáticos</label>
        <label><input type="checkbox" id="autoMemory" checked> Memoria automática</label>
        <span id="automationStatus" class="hint"></span>
        <button id="pendingAudioExport" type="button">Descargar audio pendiente</button>
      </div>
      <div class="row" id="modeRow">
        <label for="modeSelect">Objetivo de la llamada:</label>
        <select id="modeSelect"></select>
      </div>
      <div class="row hint">
        Al apretar "Empezar a escuchar", Chrome te va a pedir <strong>tu micrófono</strong> y
        después <strong>qué pestaña/pantalla compartir</strong> — elige la pestaña de la llamada
        (o "Compartir audio" si es pantalla completa). Así el susurro del copiloto (en esta
        pestaña) nunca puede colarse en lo que se transcribe.
      </div>

      <div id="clientPanel">
        <div class="label">Cliente · memoria entre llamadas</div>
        <input id="clientKey" type="text" maxlength="200" aria-label="Cliente y proyecto" placeholder="Proyecto / DemoProyecto / contacto" />
        <button id="clientLoadBtn">Recuperar antecedentes</button>
        <p class="hint">Usa el mismo nombre en cada reunión. Nueva llamada guarda los antecedentes. Déjalo vacío para mantener solo esta llamada.</p>
        <details><summary>Antecedentes anteriores</summary><div id="previousMemory" style="white-space:pre-wrap;font-size:0.85em;"></div></details>
      </div>
      <div id="contextPanel">
        <div class="label">Contexto de la llamada (quién es, en qué va el trato, qué se habló antes)</div>
        <textarea id="contextInput" placeholder="Ej: Andy, dueño de una distribuidora de abarrotes. Segunda reunión — la primera quedó en que le mandábamos precios. Su principal duda es el costo mensual y si sirve para más de una bodega."></textarea>
        <div class="row" style="margin-top:8px;">
          <button id="contextSaveBtn">💾 Guardar contexto</button>
        </div>
        <div id="contextStatus" class="hint" style="margin:6px 0 0;"></div>
      </div>

      <div id="labelPanel">
        <div class="label">Etiquetar "cliente" para esta llamada</div>
        <div class="row">
          <input type="text" id="clientLabelInput" placeholder="Nombre (ej. Andy)" />
          <button id="clientLabelBtn">✅ Usar este nombre</button>
          <button id="clientLabelClearBtn">✖️ Volver a "Desconocido"</button>
        </div>
        <div id="clientLabelStatus" class="hint" style="margin:6px 0 0;"></div>
      </div>

    </aside>

    <main id="mainCol">
      <div id="status">⏸️ pausado</div>
      <canvas id="voiceViz" width="640" height="70"></canvas>

      <div class="row" id="controlRow">
        <button id="toggle">🎤 Empezar a escuchar</button>
        <button id="audioToggle">🔊 Solo alertas críticas</button>
        <button id="ptt">🆘 Ayuda escrita (espacio)</button>
        <button id="deepBtn">🧠 Análisis profundo</button>
        <button id="resetBtn">🔄 Nueva llamada</button>
      </div>

      <div id="adviceCard" class="panel">
        <div class="label">Ahora en la llamada</div>
        <div class="content" id="advice"></div>
        <div class="supportGrid">
          <section><h3>Pregunta útil</h3><p id="questionText">—</p></section>
          <section><h3>Respuesta a objeción</h3><p id="objectionText">—</p></section>
          <section><h3>Atención</h3><p id="warningText">—</p></section>
        </div>
        <div id="latency"></div>
      </div>
      <form id="askForm"><input id="askInput" type="text" maxlength="1000" aria-label="Consulta al acompañante" placeholder="¿Qué quedó pendiente? ¿Cómo respondo esta objeción?" /><button type="submit">Consultar</button></form>

      <div id="panels">
        <div id="memoryPanel" class="panel">
          <div class="label">Memoria de la llamada · hechos y pendientes</div>
          <div id="memorySummary" class="content">Esperando conversación.</div>
          <h3>Necesidades</h3><ul id="memoryNeeds"></ul>
          <h3>Objeciones vigentes</h3><ul id="memoryObjections"></ul>
          <h3>Acuerdos confirmados</h3><ul id="memoryAgreements"></ul>
          <h3>Próximos pasos</h3><ul id="memoryNextSteps"></ul>
          <h3>Por confirmar</h3><ul id="memoryUnknowns"></ul>
        </div>
        <div class="panel">
          <div class="label">🧠 Análisis profundo (cada ~30s, vía Claude — solo texto)</div>
          <div class="content" id="deepInsight"></div>
        </div>
        <div class="panel">
          <div class="label">Historial de esta llamada (por si te lo perdiste)</div>
          <div class="content" id="adviceLog"></div>
        </div>
        <div class="panel">
          <div class="label">Transcripción (local, este canal)</div>
          <div class="content" id="transcript"></div>
        </div>
      </div>
      <div id="error"></div>
    </main>
  </div>

<script>
const params = new URLSearchParams(location.search);
const speaker = params.get("speaker") || "mezcla";
const listenOnly = speaker === "cliente";

const statusEl = document.getElementById("status");
const toggleEl = document.getElementById("toggle");
const audioToggleEl = document.getElementById("audioToggle");
const pttEl = document.getElementById("ptt");
const deepBtnEl = document.getElementById("deepBtn");
const resetEl = document.getElementById("resetBtn");
const adviceEl = document.getElementById("advice");
const deepInsightEl = document.getElementById("deepInsight");
const transcriptEl = document.getElementById("transcript");
const adviceLogEl = document.getElementById("adviceLog");

// El susurro habla por defecto (es la razón de ser del copiloto) — este toggle lo silencia
// sin cortar nada más: el consejo y el análisis profundo siguen llegando como texto igual.
let audioEnabled = true;
window.addEventListener("copilot-recording-start",()=>{stopAdviceAudio();});
let activeCallId = "";
let captureChunkMs = ${CHUNK_MS};
let activeAdviceAudio = null;
function stopAdviceAudio(){
  const previous=activeAdviceAudio;
  activeAdviceAudio=null;
  previous?.pause();
}
window.addEventListener("copilot-leave-live",stopAdviceAudio);
window.addEventListener("pagehide",stopAdviceAudio);
function showAudioPolicy(policy) {
  audioEnabled = policy === "critical";
  audioToggleEl.textContent = audioEnabled ? "🔊 Solo alertas críticas" : "🔇 Solo texto";
  audioToggleEl.classList.toggle("off", !audioEnabled);
  if (!audioEnabled) stopAdviceAudio();
}
audioToggleEl.addEventListener("click", async () => {
  try {
    const res = await fetch("/audio-policy", { method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ policy: audioEnabled ? "off" : "critical" }) });
    if (!res.ok) throw new Error("No se pudo cambiar la salida");
  } catch (e) { errorEl.textContent = e.message; }
});

function showSupport(card) {
  adviceEl.textContent = card ? card.focus || "" : "";
  document.getElementById("questionText").textContent = card && card.question || "—";
  document.getElementById("objectionText").textContent = card && card.objection || "—";
  document.getElementById("warningText").textContent = card && card.warning || "—";
}
function showMemory(memory) {
  document.getElementById("memorySummary").textContent = memory.summary || "Esperando conversación.";
  for (const [key, id] of Object.entries({ needs: "memoryNeeds", objections: "memoryObjections", agreements: "memoryAgreements", nextSteps: "memoryNextSteps", unknowns: "memoryUnknowns" })) {
    const list = document.getElementById(id);
    list.replaceChildren();
    for (const item of memory[key] || []) {
      const li = document.createElement("li"); li.textContent = item; list.appendChild(li);
    }
  }
}
document.getElementById("clientLoadBtn").addEventListener("click", async () => {
  try {
    const res = await fetch("/client", { method: "POST", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ key: document.getElementById("clientKey").value }) });
    if (!res.ok) throw new Error(await res.text());
    const result=await res.json();
    if(!result.loaded&&!result.hasAgenda){
      await window.copilotWorkflow?.openCatalog();
      const status=document.getElementById("mr-status");
      if(status)status.textContent=result.matches.length>1?"Hay varias coincidencias. Selecciona una pauta.":"No hay una pauta para este cliente. Selecciona una guardada o importa un archivo JSON.";
    }
  } catch (e) { errorEl.textContent = e.message; }
});
document.getElementById("askForm").addEventListener("submit", async (event) => {
  event.preventDefault();
  const input = document.getElementById("askInput");
  if (!input.value.trim()) return;
  try {
    const res = await fetch("/ask", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ question: input.value }) });
    if (!res.ok) throw new Error(await res.text());
    logToHistory("Tú", "fast", input.value); input.value = "";
  } catch (e) { errorEl.textContent = e.message; }
});

// --- Visualizador de voz futurista: barras reales cuando el bot habla, "respiración" idle si no. ---
const vizCanvas = document.getElementById("voiceViz");
const vizCtx = vizCanvas.getContext("2d");
let vizAudioCtx = null;
let vizAnalyser = null;
let vizSpeaking = false;

function ensureVizGraph(audioEl) {
  if (!vizAudioCtx) {
    vizAudioCtx = new (window.AudioContext || window.webkitAudioContext)();
    vizAnalyser = vizAudioCtx.createAnalyser();
    vizAnalyser.fftSize = 64;
    vizAnalyser.smoothingTimeConstant = 0.75;
  }
  const source = vizAudioCtx.createMediaElementSource(audioEl);
  source.connect(vizAnalyser);
  vizAnalyser.connect(vizAudioCtx.destination);
}

function drawViz() {
  requestAnimationFrame(drawViz);
  const w = vizCanvas.width, h = vizCanvas.height;
  vizCtx.clearRect(0, 0, w, h);
  const barCount = 32;
  const gap = 3;
  const barWidth = w / barCount - gap;
  let levels;
  if (vizSpeaking && vizAnalyser) {
    const data = new Uint8Array(vizAnalyser.frequencyBinCount);
    vizAnalyser.getByteFrequencyData(data);
    const step = data.length / barCount;
    levels = new Array(barCount);
    for (let i = 0; i < barCount; i++) levels[i] = data[Math.floor(i * step)] / 255;
  } else {
    const t = Date.now() / 1000;
    levels = new Array(barCount);
    for (let i = 0; i < barCount; i++) {
      levels[i] = 0.06 + 0.04 * Math.sin(t * 1.6 + i * 0.5);
    }
  }
  for (let i = 0; i < barCount; i++) {
    const v = Math.max(0.03, levels[i]);
    const barHeight = v * h;
    const x = i * (barWidth + gap) + gap / 2;
    const grad = vizCtx.createLinearGradient(0, h - barHeight, 0, h);
    grad.addColorStop(0, vizSpeaking ? "#ff2fd0" : "#0a4a55");
    grad.addColorStop(1, vizSpeaking ? "#00f0ff" : "#0a2a35");
    vizCtx.fillStyle = grad;
    if (vizSpeaking) {
      vizCtx.shadowColor = "rgba(0, 240, 255, 0.6)";
      vizCtx.shadowBlur = 6;
    } else {
      vizCtx.shadowBlur = 0;
    }
    vizCtx.fillRect(x, h - barHeight, barWidth, barHeight);
  }
}
requestAnimationFrame(drawViz);

function logToHistory(tag, cls, text) {
  const time = new Date().toLocaleTimeString("es-CL", { hour12: false });
  const entry = document.createElement("div");
  entry.className = "entry";
  const timeSpan = document.createElement("span");
  timeSpan.className = "time";
  timeSpan.textContent = time;
  const tagSpan = document.createElement("span");
  tagSpan.className = "tag " + cls;
  tagSpan.textContent = tag;
  entry.appendChild(timeSpan);
  entry.appendChild(tagSpan);
  entry.appendChild(document.createTextNode(text));
  adviceLogEl.appendChild(entry);
  adviceLogEl.scrollTop = adviceLogEl.scrollHeight;
}
const errorEl = document.getElementById("error");
const outDeviceEl = document.getElementById("outDevice");
const brainSelectEl = document.getElementById("brainSelect");
const brainStatusEl = document.getElementById("brainStatus");
const modeSelectEl = document.getElementById("modeSelect");
const clientLabelInputEl = document.getElementById("clientLabelInput");
const clientLabelBtnEl = document.getElementById("clientLabelBtn");
const clientLabelClearBtnEl = document.getElementById("clientLabelClearBtn");
const clientLabelStatusEl = document.getElementById("clientLabelStatus");
async function loadAutomation(){const r=await fetch('/brain');const d=await r.json();document.getElementById('autoAdvice').checked=d.automaticAdvice;document.getElementById('autoMemory').checked=d.automaticMemory;}
for(const id of ['autoAdvice','autoMemory'])document.getElementById(id).addEventListener('change',async()=>{
  try{const r=await fetch('/brain',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({brain:brainSelectEl.value,autoAdvice:document.getElementById('autoAdvice').checked,autoMemory:document.getElementById('autoMemory').checked})});if(!r.ok)throw new Error((await r.json()).error);document.getElementById('automationStatus').textContent='Guardado para esta sesión';}
  catch(e){document.getElementById('automationStatus').textContent=e.message;await loadAutomation();}
});
void loadAutomation().catch(()=>{});
const contextInputEl = document.getElementById("contextInput");
const contextSaveBtnEl = document.getElementById("contextSaveBtn");
const contextStatusEl = document.getElementById("contextStatus");

const sidebarEl = document.getElementById("sidebar");

if (listenOnly) {
  document.title = "Claw — Copiloto (canal: cliente)";
  audioToggleEl.style.display = "none";
  pttEl.style.display = "none";
  deepBtnEl.style.display = "none";
  resetEl.style.display = "none";
  sidebarEl.style.display = "none";
}

// Contexto libre de la llamada: se manda como prefijo en cada prompt de consejo/análisis
// (ver contextPrefix() del lado del server). Se repuebla al abrir por si quedó de antes.
if (!listenOnly) {
  fetch("/context").then((r) => r.json()).then((data) => {
    contextInputEl.value = data.context || "";
    contextInputEl.readOnly = !!data.contextFromAgenda;
    contextSaveBtnEl.disabled = !!data.contextFromAgenda;
    contextStatusEl.textContent = data.contextFromAgenda ? "Tomado de la pauta. Para cambiarlo, guarda una nueva versión de la pauta." : "";
  }).catch(() => {});
  contextSaveBtnEl.addEventListener("click", async () => {
    try {
      const response = await fetch("/context", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ text: contextInputEl.value }),
      });
      if (!response.ok) throw new Error((await response.json()).error || "No se pudo guardar");
      contextStatusEl.textContent = "Guardado.";
    } catch (e) {
      contextStatusEl.textContent = "Error: " + e.message;
    }
  });
}

// Nombra manualmente el canal cliente para esta llamada.
async function setClientLabel(name) {
  try {
    const res = await fetch("/label-client", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name }),
    });
    const data = await res.json();
    clientLabelStatusEl.textContent = data.current
      ? "Usando \\"" + data.current + "\\" para lo no identificado en el canal cliente."
      : "Sin etiqueta manual — vuelve a mostrar \\"Desconocido\\".";
  } catch (e) {
    clientLabelStatusEl.textContent = "Error: " + e.message;
  }
}
clientLabelBtnEl.addEventListener("click", () => {
  const name = clientLabelInputEl.value.trim();
  if (!name) { clientLabelStatusEl.textContent = "Escribe un nombre primero."; return; }
  setClientLabel(name);
});
clientLabelClearBtnEl.addEventListener("click", () => {
  clientLabelInputEl.value = "";
  setClientLabel("");
});

let listening = false;
let lastAdviceAt=0,lastResponseMs=0,lastContextAge=null,lastInferenceUI=null,lastPerformanceUI=null;
setInterval(()=>{if(!lastAdviceAt)return;document.getElementById('latency').textContent=
  (lastInferenceUI?lastInferenceUI.provider+' · '+lastInferenceUI.model+' · ':'')+
  'Consejo de hace '+Math.round((Date.now()-lastAdviceAt)/1000)+' s · modelo '+(lastResponseMs/1000).toFixed(1)+' s'+
  (lastPerformanceUI?.captureEnd?' · turno→consejo '+((lastPerformanceUI.adviceComplete-lastPerformanceUI.captureEnd)/1000).toFixed(2)+' s · transcripción '+((lastPerformanceUI.transcriptAvailable-lastPerformanceUI.captureEnd)/1000).toFixed(2)+' s':'');},1000);
let sinkId = localStorage.getItem("copilot_sink") || "";

// Poblar selector de dispositivo de salida (para forzar el susurro SOLO al audífono, sin
// depender de cuál sea la salida por defecto del sistema en ese momento).
async function populateOutputs() {
  if (listenOnly) return;
  try {
    const permissionStream=await navigator.mediaDevices.getUserMedia({ audio: true }); // revela labels de dispositivos
    permissionStream.getTracks().forEach(t=>t.stop());
    const devices = await navigator.mediaDevices.enumerateDevices();
    const outputs = devices.filter((d) => d.kind === "audiooutput");
    outDeviceEl.innerHTML = "";
    for (const d of outputs) {
      const opt = document.createElement("option");
      opt.value = d.deviceId;
      opt.textContent = d.label || d.deviceId;
      if (d.deviceId === sinkId) opt.selected = true;
      outDeviceEl.appendChild(opt);
    }
  } catch (e) {
    if (!/permission|denied|notallowed/i.test(e.message)) errorEl.textContent = "No se pudo listar dispositivos de audio: " + e.message;
  }
}
outDeviceEl.addEventListener("change", () => {
  sinkId = outDeviceEl.value;
  localStorage.setItem("copilot_sink", sinkId);
});
populateOutputs();

// Selector de cerebro (Gemini API / Claude suscripción / Ollama local) — cambia en caliente
// en el server, sin reiniciar el proceso ni cortar una llamada en curso.
async function populateBrain() {
  if (listenOnly) return;
  try {
    const res = await fetch("/brain");
    const data = await res.json();
    brainSelectEl.innerHTML = "";
    for (const opt of data.options) {
      const el = document.createElement("option");
      el.value = opt.id;
      el.textContent = opt.label + (opt.available ? "" : " — no disponible");
      el.disabled = !opt.available;
      if (opt.id === data.current) el.selected = true;
      brainSelectEl.appendChild(el);
    }
    const current = data.options.find((o) => o.id === data.current);
    brainStatusEl.textContent = current ? current.note : "";
  } catch (e) {
    brainStatusEl.textContent = "No se pudo leer el estado del cerebro.";
  }
}
brainSelectEl.addEventListener("change", async () => {
  const brain = brainSelectEl.value;
  try {
    const res = await fetch("/brain", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ brain }),
    });
    if (!res.ok) throw new Error((await res.json()).error || res.statusText);
    await populateBrain();
  } catch (e) {
    brainStatusEl.textContent = "Error al cambiar: " + e.message;
  }
});
populateBrain();

// Selector de objetivo/personalidad del susurro (cierre de venta / cuenta activa /
// entrenamiento) — cambia el prompt en caliente, no afecta el carril de análisis profundo.
async function populateMode() {
  if (listenOnly) return;
  try {
    const res = await fetch("/mode");
    const data = await res.json();
    modeSelectEl.innerHTML = "";
    for (const opt of data.options) {
      const el = document.createElement("option");
      el.value = opt.id;
      el.textContent = opt.label;
      if (opt.id === data.current) el.selected = true;
      modeSelectEl.appendChild(el);
    }
  } catch (e) {
    // silencioso: no es crítico si no carga, el server sigue con el modo por defecto
  }
}
modeSelectEl.addEventListener("change", async () => {
  const mode = modeSelectEl.value;
  try {
    const res = await fetch("/mode", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ mode }),
    });
    if (!res.ok) throw new Error((await res.json()).error || res.statusText);
  } catch (e) {
    errorEl.textContent = "Error al cambiar objetivo del susurro: " + e.message;
  }
});
populateMode();

// Conversión de audio para Whisper.
function encodeWAV(samples, sampleRate) {
  if (rustAudio) return rustAudio.api.wav(samples, sampleRate).buffer;
  const buffer = new ArrayBuffer(44 + samples.length * 2);
  const view = new DataView(buffer);
  function writeString(offset, str) {
    for (let i = 0; i < str.length; i++) view.setUint8(offset + i, str.charCodeAt(i));
  }
  writeString(0, "RIFF");
  view.setUint32(4, 36 + samples.length * 2, true);
  writeString(8, "WAVE");
  writeString(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, sampleRate, true);
  view.setUint32(28, sampleRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeString(36, "data");
  view.setUint32(40, samples.length * 2, true);
  let offset = 44;
  for (let i = 0; i < samples.length; i++, offset += 2) {
    const s = Math.max(-1, Math.min(1, samples[i]));
    view.setInt16(offset, s < 0 ? s * 0x8000 : s * 0x7fff, true);
  }
  return buffer;
}

function arrayBufferToBase64(buffer) {
  let binary = "";
  const bytes = new Uint8Array(buffer);
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode.apply(null, bytes.subarray(i, i + chunkSize));
  }
  return btoa(binary);
}

// Captura continua de audio crudo — es la única fuente de transcripción (Whisper corre del
// lado del server). Debe coincidir con CHUNK_MS del server para que las ventanas de
// reetiquetado por tiempo calcen.
//
// Dos capturas INDEPENDIENTES, sin VoiceMeeter ni ningún cable virtual:
//   - "yo"      -> tu mic real, directo (getUserMedia normal).
//   - "cliente" -> el audio de la pestaña/pantalla de la llamada, vía getDisplayMedia.
// Al capturar la pestaña de la llamada específicamente (no "todo el sistema"), el susurro
// del copiloto —que vive en OTRA pestaña— no puede colarse ahí ni por error: no es un tema
// de qué dispositivo de salida esté seleccionado, es que Chrome ni le da acceso a ese audio.
// Intervals are supplied by the server, so capture and configuration stay aligned.

${realtimeBrowserScript}
let captureMode="whisper";
const transcriptionSelect=document.getElementById('transcriptionSelect');
fetch('/transcription-mode').then(r=>r.json()).then(data=>{captureMode=data.mode;transcriptionSelect.value=data.mode;transcriptionSelect.querySelector('[value="realtime"]').disabled=!data.realtimeAvailable;document.getElementById('transcriptionStatus').textContent=data.mode==='realtime'?'API continua; consume por canal de audio.':'Local; sin API de transcripción.';});
transcriptionSelect.addEventListener('change',async()=>{try{if(listening||micCapture.ctx||callCapture.ctx)throw Error('Pausa ambos canales antes de cambiar.');const r=await fetch('/transcription-mode',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({mode:transcriptionSelect.value})});if(!r.ok)throw Error('No se pudo activar transcripción');captureMode=transcriptionSelect.value;document.getElementById('transcriptionStatus').textContent=captureMode==='realtime'?'API continua activa; sin fallback automático.':'Whisper local seleccionado explícitamente.';}catch(error){transcriptionSelect.value=captureMode;errorEl.textContent=error.message;}});
function makeCapture(tag) {
  return { ctx: null, source: null, processor: null, samples: [], startMs: 0, interval: null, tag };
}
const micCapture = makeCapture("yo");
const callCapture = makeCapture("cliente");
const captureQueue = [];
let rustAudio;
let captureBusy = false;
let captureFailure = '';
let pendingWrites = Promise.resolve();
let pendingAudioWrites = 0;
let gapWrites = Promise.resolve();
window.addEventListener('beforeunload',event=>{
  if(listening||captureBusy||captureQueue.length||pendingAudioWrites){event.preventDefault();event.returnValue='';}
});
const audioDB = new Promise((resolve,reject) => {
  const request = indexedDB.open('copilot-pending-audio',1);
  request.onupgradeneeded=()=>request.result.createObjectStore('chunks',{keyPath:'id'});
  request.onsuccess=()=>resolve(request.result);request.onerror=()=>reject(new Error('No se pudo abrir respaldo local de audio'));
});
// Attach rejection handler immediately, even before the first recording.
audioDB.catch(()=>{});
async function audioTransaction(mode,operation) {
  const db=await audioDB;
  return new Promise((resolve,reject)=>{
    const tx=db.transaction('chunks',mode);const request=operation(tx.objectStore('chunks'));
    tx.oncomplete=()=>resolve(request.result);tx.onerror=()=>reject(new Error('No se pudo guardar audio pendiente'));tx.onabort=tx.onerror;
  });
}
function recordGap(chunk,reason) {
  const gap={callId:chunk.callId,id:chunk.id||crypto.randomUUID(),startMs:chunk.chunkStartMs,endMs:chunk.chunkEndMs||Date.now(),channel:chunk.speaker||'audio',reason};
  gapWrites=gapWrites.catch(()=>{}).then(async()=>{
    const r=await fetch('/capture-gap',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(gap)});
    if(!r.ok&&r.status!==409)throw new Error('No se pudo registrar el intervalo incompleto');
  });
  gapWrites.catch(e=>{captureFailure=e.message;errorEl.textContent=e.message;});
}
function enqueueCapture(chunk) {
  if(captureMode==='realtime'){chunk.id=crypto.randomUUID();chunk.source='realtime-backup';pendingAudioWrites++;pendingWrites=pendingWrites.catch(()=>{}).then(()=>audioTransaction('readwrite',store=>store.put(chunk))).catch(error=>{recordGap(chunk,'Falló respaldo local realtime');errorEl.textContent=error.message;}).finally(()=>pendingAudioWrites--);return;}
  chunk.id=crypto.randomUUID();pendingAudioWrites++;
  pendingWrites=pendingWrites.catch(()=>{}).then(async()=>{
    let persisted=false;
    try { await audioTransaction('readwrite',store=>store.put(chunk)); persisted=true; }
    catch(e) { recordGap(chunk,'Falló respaldo local; pendiente solo en memoria');errorEl.textContent=e.message; }
    if(persisted){const {audio,...metadata}=chunk;captureQueue.push(metadata);}else captureQueue.push(chunk);
    void drainCaptures();
  }).finally(()=>{pendingAudioWrites--;});
}
document.getElementById('pendingAudioExport').addEventListener('click',async()=>{
  try {
    await pendingWrites;const chunks=await audioTransaction('readonly',store=>store.getAll());
    if(!chunks.length){errorEl.textContent='No hay audio pendiente en este navegador.';return;}
    const url=URL.createObjectURL(new Blob([JSON.stringify({format:'copilot-pending-audio-v1',chunks})],{type:'application/json'}));
    const link=document.createElement('a');link.href=url;link.download='copiloto-audio-pendiente.json';link.click();setTimeout(()=>URL.revokeObjectURL(url),1000);
  }catch(e){errorEl.textContent=e.message;}
});
async function recoverCaptureQueue() {
  const saved=await audioTransaction('readonly',store=>store.getAll());
  for(const chunk of saved.filter(c=>c.callId===activeCallId&&c.source!=='realtime-backup').sort((a,b)=>a.chunkStartMs-b.chunkStartMs))
    if(!captureQueue.some(c=>c.id===chunk.id)){const {audio,...metadata}=chunk;captureQueue.push(metadata);}
  if(saved.some(c=>c.callId!==activeCallId))errorEl.textContent='Hay audio pendiente de otra reunión guardado en este navegador; revisa el historial antes de borrar datos.';
  if(captureQueue.length)void drainCaptures();
}
async function drainCaptures() {
  if(captureMode==='realtime')return;
  if (captureBusy) return;
  captureBusy = true;
  try {
    while (captureQueue.length) {
      const chunk=captureQueue[0];
      if(chunk.callId!==activeCallId){captureFailure='Audio pendiente de otra llamada; se conserva el respaldo';break;}
      const lag=Date.now()-chunk.chunkStartMs;
      if(lag>15000)errorEl.textContent='Transcripción atrasada '+Math.round(lag/1000)+' s. El audio pendiente se conserva.';
      const controller=new AbortController();const timeout=setTimeout(()=>controller.abort(),18000);
      try {
        const audioChunk=chunk.audio?chunk:await audioTransaction('readonly',store=>store.get(chunk.id));
        if(!audioChunk)throw new Error('No se encontró respaldo del audio pendiente');
        const res=await fetch('/transcribe-chunk',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(audioChunk),signal:controller.signal});
        if(!res.ok)throw new Error(res.status===409?'La llamada cambió; audio conservado':'Falló la transcripción; audio conservado');
        await audioTransaction('readwrite',store=>store.delete(chunk.id));
        captureQueue.shift();captureFailure='';
      } catch(e) {
        captureFailure=e.message;errorEl.textContent='Captura: '+e.message+' · Pausa y reanuda para reintentar.';
        recordGap(chunk,'Resultado incierto de transcripción; respaldo local pendiente');break;
      } finally {clearTimeout(timeout);}
    }
  } finally {captureBusy=false;}
}

function flushCapture(cap, final = false) {
  if (!cap.ctx || cap.samples.length === 0) return;
  const sampleRate = cap.ctx.sampleRate;
  const startedAt = cap.startMs;
  const totalLength = cap.samples.reduce((sum, a) => sum + a.length, 0);
  const merged = new Float32Array(totalLength);
  let offset = 0;
  for (const chunk of cap.samples) {
    merged.set(chunk, offset);
    offset += chunk.length;
  }
  cap.samples = [];
  cap.startMs = Date.now();

  if (!totalLength) return;
  if (rustAudio) {
    if (!rustAudio.api.audible(merged)) return;
  } else {
    let energy = 0;
    for (const sample of merged) energy += sample * sample;
    if (Math.sqrt(energy / totalLength) < 0.0001) return;
  }

  if (!activeCallId) return;
  // A delayed browser timer can accumulate more than the STT server's 15-second cap.
  const maxFrames=Math.floor(sampleRate*10);
  for(let offset=0;offset<merged.length;offset+=maxFrames){
    const samples=merged.subarray(offset,Math.min(offset+maxFrames,merged.length));
    const wavBuffer=encodeWAV(samples,sampleRate);
    const chunkStartMs=startedAt+offset/sampleRate*1000;
    enqueueCapture({audio:arrayBufferToBase64(wavBuffer),chunkStartMs,speaker:cap.tag,callId:activeCallId,
      chunkEndMs:chunkStartMs+samples.length/sampleRate*1000});
  }

}

async function wireCapture(cap, stream) {
  cap.ctx = new AudioContext();
  cap.samples=[];cap.startMs=Date.now();cap.stopping=false;
  try {
    if(captureMode==='realtime'){
      cap.realtime=new RealtimeCapture(cap.tag,activeCallId,
        text=>{document.getElementById('realtimePartial-'+cap.tag).textContent=text?cap.tag+' (provisional): '+text:'';},
        error=>{errorEl.textContent=error.message+' · Sin fallback automático. Pausa y elige Whisper local si deseas cambiar.';recordGap({callId:activeCallId,chunkStartMs:cap.startMs,speaker:cap.tag},'Realtime interrumpido; revisar respaldo local');});
    }
    if (!rustAudio && window.copilotWasm) {
      const [{api}, module] = await Promise.all([
        window.copilotWasm(),
        WebAssembly.compileStreaming(fetch('/copilot_pcm.wasm'))
      ]);
      rustAudio = {api, module};
    }
    await cap.ctx.audioWorklet.addModule('/copilot-audio-worklet.js');
    cap.source=cap.ctx.createMediaStreamSource(stream);
    cap.processor=new AudioWorkletNode(cap.ctx,'copilot-pcm',
      rustAudio ? {processorOptions:{module:rustAudio.module}} : undefined);
    cap.processor.port.onmessage=({data})=>{
      if(data.samples){cap.samples.push(data.samples);cap.realtime?.observe(data.samples,cap.ctx.sampleRate);}
      if(data.flushed&&cap.flushDone)cap.flushDone();
    };
    const silentGain=cap.ctx.createGain();silentGain.gain.value=0;
    cap.source.connect(cap.processor);cap.processor.connect(silentGain);silentGain.connect(cap.ctx.destination);
    cap.source._stream=stream;
    await cap.ctx.resume();
    cap.interval=setInterval(()=>flushCapture(cap),captureChunkMs);
    if(cap.realtime)await cap.realtime.start(stream);
  } catch(error){clearInterval(cap.interval);flushCapture(cap,true);await cap.realtime?.dispose();cap.realtime=null;stream.getTracks().forEach(t=>t.stop());await cap.ctx.close();cap.ctx=null;throw error;}
}
async function stopCapture(cap) {
  if(cap.stopping)return cap.stopping;
  if(!cap.ctx){cap.displayStream?.getTracks().forEach(t=>t.stop());cap.displayStream=null;return;}
  cap.stopping=(async()=>{
    clearInterval(cap.interval);cap.interval=null;
    cap.source.disconnect();
    await new Promise(resolve=>{
      const timer=setTimeout(()=>{recordGap({callId:activeCallId,chunkStartMs:cap.startMs,speaker:cap.tag},'No se confirmó el último bloque de audio');resolve();},1500);
      cap.flushDone=()=>{clearTimeout(timer);resolve();};cap.processor.port.postMessage({flush:crypto.randomUUID()});
    });
    flushCapture(cap,true);cap.flushDone=null;
    let realtimeError;try{await cap.realtime?.stop();}catch(error){realtimeError=error;}cap.realtime=null;document.getElementById("realtimePartial-"+cap.tag).textContent="";
    cap.processor.disconnect();cap.source._stream.getTracks().forEach(t=>t.stop());
    cap.displayStream?.getTracks().forEach(t=>t.stop());cap.displayStream=null;
    await cap.ctx.close();cap.ctx=null;cap.samples=[];if(cap.tag==='yo')window.copilotMicrophone?.idle();if(realtimeError)throw realtimeError;
  })();
  try {await cap.stopping;}finally{cap.stopping=null;}
}

async function startMicCapture() {
  if (micCapture.ctx) return;
  if (window.copilotWasm) await window.copilotWasm();
  window.copilotMicrophone?.stopPreview();
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: window.copilotMicrophone?.constraints()||{ echoCancellation: false, autoGainControl: false, noiseSuppression: false },
  });
  try{await wireCapture(micCapture, stream);window.copilotMicrophone?.active(stream.getAudioTracks()[0]);}catch(error){stream.getTracks().forEach(t=>t.stop());throw error;}
}

/**
 * Pide compartir la PESTAÑA (o pantalla) de la llamada — Chrome muestra el selector nativo.
 * Elegir "Esta pestaña" en la ventana de Meet/Zoom-web es lo ideal: Chrome entrega SOLO el
 * audio de esa pestaña, nada del resto del sistema ni de esta página del copiloto. Si la
 * llamada corre en una app nativa (no en el navegador), elegir "Pantalla completa" y activar
 * "Compartir audio del sistema" — ahí sí es una mezcla de todo el audio del sistema, así que
 * conviene mantener "Salida del susurro" en un dispositivo específico (no el default) como
 * respaldo para no capturarse a sí mismo en ese modo.
 */
async function selectMeetingDisplay(){
  if(callCapture.displayStream?.getVideoTracks().some(t=>t.readyState==='live'))return callCapture.displayStream;
  const stream=await navigator.mediaDevices.getDisplayMedia({video:true,audio:true,selfBrowserSurface:'exclude'});
  if(!stream.getAudioTracks().some(t=>t.readyState==='live')){stream.getTracks().forEach(t=>t.stop());throw Error('Selecciona la pantalla o pestaña de reunión e incluye su audio.');}
  callCapture.displayStream=stream;callCapture.displaySurface=stream.getVideoTracks()[0]?.getSettings().displaySurface;
  return stream;
}

async function startCallCapture() {
  if (callCapture.ctx) return;
  const stream = await selectMeetingDisplay();
  const audioOnly = new MediaStream(stream.getAudioTracks());
  if (audioOnly.getAudioTracks().length === 0) {
    stream.getTracks().forEach(t=>t.stop());callCapture.displayStream=null;
    throw new Error('No se compartió audio — al elegir qué compartir, activa "Compartir audio de la pestaña/sistema".');
  }
  try{await wireCapture(callCapture, audioOnly);}catch(error){stream.getTracks().forEach(t=>t.stop());callCapture.displayStream=null;throw error;}
  // Si el usuario corta el compartir desde la barra de Chrome ("Dejar de compartir"),
  // apagamos la captura en vez de quedar con un stream muerto.
  audioOnly.getAudioTracks()[0].addEventListener("ended", () => {
    if(callCapture.stopping)return;
    errorEl.textContent='Se desconectó el audio del cliente. Pausa y reanuda para compartirlo otra vez.';
    recordGap({callId:activeCallId,chunkStartMs:Date.now(),speaker:'cliente'},'Canal del cliente desconectado; cobertura posterior no confirmada');
    void stopCapture(callCapture).then(updateStatus);
  });
}

async function startChunkCapture() {
  const res = await fetch("/state");
  if (!res.ok) throw new Error("No se pudo recuperar la llamada");
  const state = await res.json();
  activeCallId = state.callId;
  captureChunkMs = state.chunkMs;
  captureMode=state.transcriptionMode||"whisper";document.getElementById("transcriptionSelect").value=captureMode;document.getElementById("transcriptionSelect").disabled=true;
  await recoverCaptureQueue();
  await startMicCapture();
  await startCallCapture();
}

async function stopChunkCapture() {
  const stopped=await Promise.allSettled([stopCapture(micCapture),stopCapture(callCapture)]);document.getElementById("transcriptionSelect").disabled=false;
  const failure=stopped.find(result=>result.status==='rejected');if(failure)throw failure.reason;
  await pendingWrites;
  if(captureQueue.length&&!captureBusy)await drainCaptures();
  while(captureBusy)await new Promise(r=>setTimeout(r,50));
  await gapWrites;
  if(captureQueue.length||captureFailure)throw new Error(captureFailure||'Audio pendiente; no se puede confirmar guardado completo');
  statusEl.textContent=captureMode==='realtime'?'Finales guardados; respaldo de audio realtime conservado para revisión.':'Guardado completo';
}

function updateStatus() {
  if (!listening) { statusEl.textContent = "⏸️ pausado"; return; }
  statusEl.textContent = 'Micrófono: '+(micCapture.ctx?'conectado':'desconectado')+' · Cliente: '+(callCapture.ctx?'conectado':'desconectado');
}

async function playAdvice(base64) {
  if(window.copilotScreenRecorder?.active && window.copilotScreenRecorder?.silenceAssistant) throw Error("Voz silenciada durante la grabación de audio del sistema.");
  stopAdviceAudio();
  const audioEl = new Audio("data:audio/wav;base64," + base64);
  activeAdviceAudio = audioEl;
  try {
    ensureVizGraph(audioEl);
  } catch (e) {
    // Si el navegador no soporta Web Audio API o falla la conexión, seguimos sin visualizador.
  }
  audioEl.addEventListener("play", () => { vizSpeaking = true; });
  audioEl.addEventListener("ended", () => { vizSpeaking = false; });
  audioEl.addEventListener("pause", () => { vizSpeaking = false; });
  try {
    if (sinkId && typeof audioEl.setSinkId === "function") {
      await audioEl.setSinkId(sinkId);
    }
  } catch (e) {
    if(activeAdviceAudio===audioEl)errorEl.textContent = "No se pudo fijar el dispositivo de salida: " + e.message;
  }
  if(activeAdviceAudio!==audioEl)return;
  if (vizAudioCtx && vizAudioCtx.state === "suspended") {
    vizAudioCtx.resume().catch(() => {});
  }
  try{await audioEl.play();}
  catch(error){if(activeAdviceAudio!==audioEl&&error.name==="AbortError")return;throw error;}
}

if (!listenOnly) {
  const es = new EventSource("/events");
  const renderMessage = (ev) => {
    if (ev.data.startsWith(":")) return;
    let obj;
    try { obj = JSON.parse(ev.data); } catch { return; }
    window.dispatchEvent(new CustomEvent("copilot-event", { detail: obj }));
    if (obj.audioPolicy) showAudioPolicy(obj.audioPolicy);
    if (obj.clientKey !== undefined) document.getElementById("clientKey").value = obj.clientKey;
    if (obj.previousMemory) {
      const memory = obj.previousMemory;
      document.getElementById("previousMemory").textContent = [memory.summary,
        ...memory.needs.map((s) => "Necesidad: " + s), ...memory.objections.map((s) => "Objeción anterior: " + s),
        ...memory.agreements.map((s) => "Acuerdo anterior: " + s), ...memory.nextSteps.map((s) => "Pendiente anterior: " + s),
        ...memory.unknowns.map((s) => "Por confirmar: " + s)].filter(Boolean).join("\\n") || "Sin antecedentes guardados.";
    }
    if (obj.performance?.adviceComplete) lastPerformanceUI=obj.performance;
    if (obj.inference) lastInferenceUI=obj.inference;
    if (obj.memory) showMemory(obj.memory);
    if (obj.context !== undefined && (!activeCallId || obj.callId === activeCallId || obj.reset || obj.state)) {
      contextInputEl.value = obj.context;
      const fromAgenda = !!obj.contextFromAgenda;
      contextInputEl.readOnly = fromAgenda;
      contextSaveBtnEl.disabled = fromAgenda;
      contextStatusEl.textContent = fromAgenda ? "Tomado de la pauta. Para cambiarlo, guarda una nueva versión de la pauta." : "";
    }
    if (obj.state || obj.reset) {
      if (activeCallId && activeCallId !== obj.callId) {
        captureQueue.length = 0;
        micCapture.samples = []; callCapture.samples = [];
        micCapture.startMs = Date.now(); callCapture.startMs = Date.now();
        transcriptEl.textContent = ""; adviceLogEl.textContent = ""; deepInsightEl.textContent = "";
        stopAdviceAudio();
        document.getElementById("clientKey").value = "";
        document.getElementById("previousMemory").textContent = "";
      }
      activeCallId = obj.callId;
      if (obj.chunkMs) captureChunkMs = obj.chunkMs;
      if (obj.context !== undefined) contextInputEl.value = obj.context;
      if (obj.state) transcriptEl.textContent = "";
      showSupport(obj.support || null);
    }
    if (obj.advice) {
      showSupport(obj.support || { focus: obj.advice });
      logToHistory("⚡", "fast", obj.advice);
      if(obj.adviceAt)lastAdviceAt=obj.adviceAt;
      if(obj.inference)lastInferenceUI=obj.inference;
      if(obj.responseMs!==undefined)lastResponseMs=obj.responseMs;
      if(obj.contextAgeMs!==undefined)lastContextAge=obj.contextAgeMs;
    } else if (obj.silent) {
      adviceEl.textContent = "🤫";
    } else if (obj.transcriptSegments) {
      for (const seg of obj.transcriptSegments) {
        const label = seg.speaker && seg.speaker !== "mezcla" ? "[" + seg.speaker + "] " : "";
        transcriptEl.textContent += label + seg.text + "\\n";
      }
      transcriptEl.scrollTop = transcriptEl.scrollHeight;
    } else if (obj.deepInsight) {
      deepInsightEl.textContent = obj.deepInsight;
      logToHistory("🧠", "deep", obj.deepInsight);
    } else if (obj.error) {
      errorEl.textContent = obj.error;
    }
    if (obj.audio && obj.critical && audioEnabled && !document.getElementById("cw-live")?.hidden) playAdvice(obj.audio).catch(e=>{errorEl.textContent=e.message;});
  };
  ${advicePresentationScript}
}

toggleEl.addEventListener("click", () => {
  listening = !listening;
  toggleEl.classList.toggle("on", listening);
  toggleEl.textContent = listening ? "⏸ Detener" : "🎤 Empezar a escuchar";
  if (listening) {
    startChunkCapture().catch((e) => {
      errorEl.textContent = "No se pudo capturar audio: " + e.message;
      // Si falló a medio camino (ej. canceló el selector de pantalla tras dar el mic),
      // no dejar half-listening: apagar todo y volver el botón a su estado inicial.
      void stopChunkCapture().catch(e=>{errorEl.textContent=e.message;});
      listening = false;
      toggleEl.classList.remove("on");
      toggleEl.textContent = "🎤 Empezar a escuchar";
      updateStatus();
    });
  } else {
    void stopChunkCapture().then(()=>{statusEl.textContent='Guardado completo';}).catch(e=>{errorEl.textContent=e.message;});
  }
  updateStatus();
});

if (!listenOnly) {
  pttEl.addEventListener("click", () => {
    fetch("/push-to-talk", { method: "POST" }).catch(() => {});
  });
  deepBtnEl.addEventListener("click", () => {
    fetch("/deep-analysis", { method: "POST" }).catch(() => {});
  });
  document.addEventListener("keydown", (e) => {
    if (e.code === "Space" && e.target === document.body) {
      e.preventDefault();
      fetch("/push-to-talk", { method: "POST" }).catch(() => {});
    }
  });
  resetEl.addEventListener("click", async () => {
    if (!confirm("¿Empezar una llamada nueva? Se borra el contexto de la anterior.")) return;
    try {await stopChunkCapture();listening=false;updateStatus();}catch(e){errorEl.textContent=e.message;return;}
    fetch("/reset", { method: "POST" }).then((res) => {
      if (!res.ok) throw new Error("No se pudo guardar y cerrar la llamada anterior");
      transcriptEl.textContent = "";
      adviceEl.textContent = "";
      deepInsightEl.textContent = "";
      adviceLogEl.textContent = "";
      errorEl.textContent = "";
      clientLabelInputEl.value = "";
      clientLabelStatusEl.textContent = "";
      contextInputEl.value = "";
      contextStatusEl.textContent = "";
    }).catch((e) => { errorEl.textContent = e.message; });
  });
}
window.copilotCapture={
  selectDisplay:selectMeetingDisplay,
  recordingSources:()=>({micstream:micCapture.source?._stream,callstream:callCapture.source?._stream,displayStream:callCapture.displayStream,callAudioIsTab:callCapture.displaySurface==='browser',callId:activeCallId}),
  status:()=>({microphone:!!micCapture.ctx,call:!!callCapture.ctx,listening,transcriptionFailed:!!(micCapture.realtime?.failed||callCapture.realtime?.failed)}),
  audio:policy=>{audioEnabled=policy!=="off";showAudioPolicy(policy);},
  start:async()=>{try{await startChunkCapture();listening=true;updateStatus();}catch(error){await stopChunkCapture().catch(()=>{});listening=false;updateStatus();throw error;}},
  pause:async()=>{listening=false;updateStatus();await stopChunkCapture();}
};
</script>
${meetingReviewUI}
${copilotWorkflowUI}
${recorderUI}
</body>
</html>`;
}

export function startCopilotServer(): void {
  const useTls = existsSync(TLS_CERT_PATH) && existsSync(TLS_KEY_PATH);
  const scheme = useTls ? "https" : "http";

  const liveLab = new LiveLab(() => callContext);
  const requestHandler = async (req: IncomingMessage, res: ServerResponse): Promise<void> => {
    const url = new URL(req.url ?? "/", `${scheme}://localhost:${COPILOT_PORT}`);
    const method = req.method ?? "GET";
    if (await credentialSettings.handle(req, res, url.pathname, `${scheme}://localhost:${COPILOT_PORT}`)) return;
    if (method==='POST'&&url.pathname==='/speak-advice') {
      try {const body=JSON.parse(await readBody(req));if(typeof body.text!=='string'||!body.text.trim()||body.text.length>500)throw Error();
        const audio=await synthesize(body.text);if(!audio){res.writeHead(503);res.end();return;}
        res.writeHead(200,{'Content-Type':'application/json'});res.end(JSON.stringify({audio}));
      }catch{res.writeHead(400);res.end();}return;
    }
    if (await realtimeAPI.handle(req,res,url.pathname,`${scheme}://localhost:${COPILOT_PORT}`)) return;
    if (url.pathname === '/transcription-mode') {
      res.setHeader('Cache-Control','no-store');
      if(method==='POST'){
        if(!['127.0.0.1','::1','::ffff:127.0.0.1'].includes(req.socket.remoteAddress??'') || req.headers.origin!==`${scheme}://localhost:${COPILOT_PORT}`){res.writeHead(403);res.end();return;}
        try {if(reviewStore.load(currentCall.id).workflow.running||realtimeAPI.active)throw Error();const body=JSON.parse(await readBody(req));if(!['whisper','realtime'].includes(body.mode))throw Error();if(body.mode==='realtime'&&!process.env.OPENAI_API_KEY)throw Error();transcriptionMode=body.mode;}catch{res.writeHead(400);res.end(JSON.stringify({error:'Modo no disponible; revisa API key o elige Whisper local.'}));return;}
      }
      res.writeHead(200,{'Content-Type':'application/json'});res.end(JSON.stringify({mode:transcriptionMode,realtimeAvailable:!!process.env.OPENAI_API_KEY}));return;
    }
    if (await liveLab.handle(req, res, url.pathname, `${scheme}://localhost:${COPILOT_PORT}`)) return;
    if (await reviewAPI.handle(req, res, url.pathname, currentCall.id)) return;

    if (method === 'GET' && url.pathname === '/copilot-audio-worklet.js') {
      res.writeHead(200, { 'Content-Type': 'application/javascript', 'Cache-Control': 'no-cache' });
      res.end(readFileSync(assetPath('src/voice/copilot-audio-worklet.js'), 'utf8')); return;
    }
    if (method === 'POST' && url.pathname === '/capture-gap') {
      try {
        const gap = JSON.parse(await readBody(req));
        if (gap.callId !== currentCall.id) { res.writeHead(409); res.end(); return; }
        reviewStore.captureGap(currentCall.id, gap);
        res.writeHead(204); res.end();
      } catch { res.writeHead(400); res.end('Intervalo inválido'); }
      return;
    }
    if (method === "GET" && url.pathname === "/") {
      res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
      res.end(renderCopilotPage());
      return;
    }
    if (method === "GET" && url.pathname === "/health") {
      return handleHealth(req, res);
    }
    if (method === "GET" && url.pathname === "/state") {
      res.writeHead(200, { "Content-Type": "application/json" });
      res.end(JSON.stringify({ callId: currentCall.id, chunkMs: CHUNK_MS, transcriptionMode, memory: currentCall.memory,
        support: currentCall.support, context: callContext, contextFromAgenda: !!reviewStore.load(currentCall.id).agenda, audioPolicy, clientKey: currentCall.clientKey,
        previousMemory: currentCall.previousMemory }));
      return;
    }
    if (method === "GET" && url.pathname === "/brain") {
      return handleGetBrain(req, res);
    }
    if (method === "POST" && url.pathname === "/brain") {
      return handleSetBrain(req, res);
    }
    if (method === "GET" && url.pathname === "/mode") {
      return handleGetMode(req, res);
    }
    if (method === "POST" && url.pathname === "/mode") {
      return handleSetMode(req, res);
    }
    if (method === "GET" && url.pathname === "/events") {
      handleEvents(req, res);
      return;
    }
    if (method === "POST" && url.pathname === "/push-to-talk") {
      handlePushToTalk(req, res);
      return;
    }
    if (method === "POST" && url.pathname === "/ask") return handleAsk(req, res);
    if (method === "POST" && url.pathname === "/client") return handleClient(req, res);
    if (method === "POST" && url.pathname === "/audio-policy") return handleAudioPolicy(req, res);
    if (method === "POST" && url.pathname === "/deep-analysis") {
      handleDeepAnalysis(req, res);
      return;
    }
    if (method === "POST" && url.pathname === "/reset") {
      return handleReset(req, res);
    }
    if (method === "POST" && url.pathname === "/label-client") {
      return handleSetClientLabel(req, res);
    }
    if (method === "GET" && url.pathname === "/context") {
      return handleGetContext(req, res);
    }
    if (method === "POST" && url.pathname === "/context") {
      return handleSetContext(req, res);
    }
    if (method === "POST" && url.pathname === "/transcribe-chunk") {
      return handleTranscribeChunk(req, res);
    }

    res.writeHead(404, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ error: "Not found" }));
  };

  const server = useTls
    ? https.createServer(
        { cert: readFileSync(TLS_CERT_PATH), key: readFileSync(TLS_KEY_PATH) },
        requestHandler
      )
    : http.createServer(requestHandler);

  if (!useTls) {
    console.warn(
        "[copilot] Sin certificado TLS: abre desde localhost para permitir la captura; " +
        "el acceso desde otra máquina requiere HTTPS."
    );
  }

  server.listen(COPILOT_PORT, process.env.COPILOT_HOST ?? "127.0.0.1", () => {
    const brainInfo = COPILOT_BRAIN === "openai" ? `OpenAI API (${apiBrain.model})` : COPILOT_BRAIN === "codex" ? "Codex (suscripción ChatGPT)" : COPILOT_BRAIN === "cli" ? `cli (${COPILOT_MODEL})` : `openrouter (${COPILOT_OR_MODEL})`;
    console.log(`🎧 Copiloto de llamada escuchando en ${scheme}://localhost:${COPILOT_PORT}`);
    console.log(`   → Cerebro: ${brainInfo}`);
    console.log(`   → Ventana principal: abre esa URL. Ventana solo-escucha: agrega ?speaker=cliente`);
  });
}

startCopilotServer();
