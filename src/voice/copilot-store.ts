import { mergeMemoryLists, preferredMemorySummary, archiveText, storedStringTail, validTranscriptEntry } from './copilot-store-data.js';
import { existsSync, mkdirSync, readFileSync, renameSync, writeFileSync, rmSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { randomUUID, createHash } from "node:crypto";
import { emptyMemory, parseAnalysis, type CallMemory, type SupportCard } from "./copilot-companion.js";

export interface CallSnapshot {
  id: string;
  startedAt: string;
  context: string;
  clientLabel: string | null;
  memory: CallMemory;
  support: SupportCard | null;
  transcript: Array<{ speaker: string; text: string; ts: number }>;
  clientKey: string;
  previousMemory: CallMemory;
  previousTranscript: string[];
}

export function newCall(): CallSnapshot {
  return { id: randomUUID(), startedAt: new Date().toISOString(), context: "",
    clientLabel: null, memory: emptyMemory(), support: null, transcript: [], clientKey: "", previousMemory: emptyMemory(), previousTranscript: [] };
}

/** Local snapshots survive refresh/restart, with separate archives for each call. */
export class CopilotStore {
  constructor(private readonly directory: string) {}

  deleteCall(id: string, clearClient?: string): void {
    if (!/^[a-f0-9-]{36}$/.test(id)) throw new Error("ID inválido");
    const archive = join(this.directory, id + ".json");
    const currentPath = join(this.directory, "current.json");
    const source = existsSync(archive) ? archive : currentPath;
    if (existsSync(source)) {
      const call = JSON.parse(readFileSync(source, "utf8")) as CallSnapshot;
      if (call.id === id) {
        if (clearClient && clearClient !== call.clientKey) throw new Error("Cliente no coincide; no se borró memoria compartida");
        if (clearClient) rmSync(this.clientPath(clearClient), { force: true });
        rmSync(source, { force: true });
      }
    }
    if (existsSync(currentPath)) {
      const current = JSON.parse(readFileSync(currentPath, "utf8")) as CallSnapshot;
      if (current.id === id) rmSync(currentPath, { force: true });
    }
    rmSync(archive, { force: true });
  }

  expiredCallIds(days: number): string[] {
    if (!(days > 0) || !existsSync(this.directory)) return [];
    const cutoff = Date.now() - days * 86400000;
    return readdirSync(this.directory).filter(name => /^[a-f0-9-]{36}\.json$/.test(name) && statSync(join(this.directory, name)).mtimeMs < cutoff).map(name => name.slice(0, -5));
  }

  load(): CallSnapshot {
    const path = join(this.directory, "current.json");
    if (!existsSync(path)) return newCall();
    try {
      const value = JSON.parse(readFileSync(path, "utf8")) as CallSnapshot;
      const parsed = parseAnalysis(JSON.stringify({ memory: value.memory }));
      if (!parsed || !/^[a-f0-9-]{36}$/.test(value.id) || typeof value.context !== "string") return newCall();
      const transcript = Array.isArray(value.transcript) ? value.transcript.filter((entry) =>
        validTranscriptEntry(entry.speaker, entry.text, entry.ts)) : [];
      return { ...value, memory: parsed.memory, transcript, clientKey: value.clientKey || "",
        previousMemory: parseAnalysis(JSON.stringify({ memory: value.previousMemory }))?.memory ?? emptyMemory(),
        previousTranscript: storedStringTail(value.previousTranscript) };
    } catch { return newCall(); }
  }

  save(call: CallSnapshot): void {
    mkdirSync(this.directory, { recursive: true });
    const path = join(this.directory, "current.json");
    const temp = path + ".tmp";
    writeFileSync(temp, JSON.stringify(call, null, 2), "utf8");
    renameSync(temp, path);
  }

  archive(call: CallSnapshot): void {
    mkdirSync(this.directory, { recursive: true });
    if (!/^[a-f0-9-]{36}$/.test(call.id)) throw new Error("ID de llamada inválido");
    writeFileSync(join(this.directory, call.id + ".json"), JSON.stringify(call, null, 2), "utf8");
    if (call.clientKey) {
      const previous = call.previousMemory;
      const memory = call.memory;
      const merged: CallMemory = { summary: typeof memory.summary === "string" && typeof previous.summary === "string" ? preferredMemorySummary(memory.summary, previous.summary) : memory.summary || previous.summary,
        needs: (Array.isArray(previous.needs) && Object.keys(previous.needs).length === previous.needs.length && previous.needs.every(v => typeof v === "string") && Array.isArray(memory.needs) && Object.keys(memory.needs).length === memory.needs.length && memory.needs.every(v => typeof v === "string") ? mergeMemoryLists(previous.needs, memory.needs) : [...new Set([...previous.needs, ...memory.needs])].slice(-12)),
        objections: (Array.isArray(previous.objections) && Object.keys(previous.objections).length === previous.objections.length && previous.objections.every(v => typeof v === "string") && Array.isArray(memory.objections) && Object.keys(memory.objections).length === memory.objections.length && memory.objections.every(v => typeof v === "string") ? mergeMemoryLists(previous.objections, memory.objections) : [...new Set([...previous.objections, ...memory.objections])].slice(-12)),
        agreements: (Array.isArray(previous.agreements) && Object.keys(previous.agreements).length === previous.agreements.length && previous.agreements.every(v => typeof v === "string") && Array.isArray(memory.agreements) && Object.keys(memory.agreements).length === memory.agreements.length && memory.agreements.every(v => typeof v === "string") ? mergeMemoryLists(previous.agreements, memory.agreements) : [...new Set([...previous.agreements, ...memory.agreements])].slice(-12)),
        nextSteps: (Array.isArray(previous.nextSteps) && Object.keys(previous.nextSteps).length === previous.nextSteps.length && previous.nextSteps.every(v => typeof v === "string") && Array.isArray(memory.nextSteps) && Object.keys(memory.nextSteps).length === memory.nextSteps.length && memory.nextSteps.every(v => typeof v === "string") ? mergeMemoryLists(previous.nextSteps, memory.nextSteps) : [...new Set([...previous.nextSteps, ...memory.nextSteps])].slice(-12)),
        unknowns: (Array.isArray(previous.unknowns) && Object.keys(previous.unknowns).length === previous.unknowns.length && previous.unknowns.every(v => typeof v === "string") && Array.isArray(memory.unknowns) && Object.keys(memory.unknowns).length === memory.unknowns.length && memory.unknowns.every(v => typeof v === "string") ? mergeMemoryLists(previous.unknowns, memory.unknowns) : [...new Set([...previous.unknowns, ...memory.unknowns])].slice(-12)) };
      const path = this.clientPath(call.clientKey);
      mkdirSync(join(this.directory, "clients"), { recursive: true });
      // Preserve the closing exchanges even if they happened after the last summary.
      const transcript = call.transcript.slice(-12).map((entry) => `${entry.speaker}: ${(typeof entry.text === "string" ? archiveText(entry.text) : (entry.text as unknown as { slice(start: number, end: number): string }).slice(0, 300))}`);
      writeFileSync(path + ".tmp", JSON.stringify({ memory: merged, lastCall: call.id, transcript }, null, 2), "utf8");
      renameSync(path + ".tmp", path);
    }
  }

  private clientPath(key: string): string {
    const hash = createHash("sha256").update(key.normalize("NFKC").trim().toLocaleLowerCase("es")).digest("hex");
    return join(this.directory, "clients", hash + ".json");
  }

  loadClient(key: string): CallMemory {
    const path = this.clientPath(key);
    if (!existsSync(path)) return emptyMemory();
    const value = readFileSync(path, "utf8");
    const memory = parseAnalysis(value)?.memory;
    if (!memory) throw new Error("La memoria del cliente no tiene un formato válido");
    return memory;
  }

  loadClientTranscript(key: string): string[] {
    const path = this.clientPath(key);
    if (!existsSync(path)) return [];
    const value = JSON.parse(readFileSync(path, "utf8")) as { transcript?: unknown };
    return storedStringTail(value.transcript);
  }
}
