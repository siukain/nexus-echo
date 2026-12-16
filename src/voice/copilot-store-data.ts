import { createRequire as storeDataRequire } from 'node:module';
const __storeDataNative = process.env.RUST_ANYTHING_MODE === 'old' || process.env.RUST_ANYTHING_UNIT_COPILOT_STORE_DATA === 'original'
  ? null : (() => { try { return storeDataRequire(import.meta.url)('../../rust/copilot-store-data-rs/index.cjs'); }
    catch (cause) { throw new Error('No se pudo cargar el núcleo Rust de almacenamiento. Ejecuta npm run native:build.', {cause}); } })();
if (__storeDataNative) {
  // @ts-ignore The public functions are deliberately rebound to native forwarding facades.
  mergeMemoryLists = (previous: string[], current: string[]) => __storeDataNative.mergeMemoryLists(previous, current);
  // @ts-ignore The public functions are deliberately rebound to native forwarding facades.
  preferredMemorySummary = (current: string, previous: string) => __storeDataNative.preferredMemorySummary(current, previous);
  // @ts-ignore The public functions are deliberately rebound to native forwarding facades.
  archiveText = (text: string) => __storeDataNative.archiveText(text);
  // @ts-ignore The public functions are deliberately rebound to native forwarding facades.
  storedStringTail = (value: unknown) => __storeDataNative.storedStringTail(value);
  // @ts-ignore The public functions are deliberately rebound to native forwarding facades.
  preservedProgressKeys = (keys: string[], ids: string[], texts: string[], priorIds: string[], priorTexts: string[]) => __storeDataNative.preservedProgressKeys(keys, ids, texts, priorIds, priorTexts);
  // @ts-ignore The public functions are deliberately rebound to native forwarding facades.
  captureGapCoverage = (channels: string[], starts: number[], ends: number[], reasons: string[]) => __storeDataNative.captureGapCoverage(channels, starts, ends, reasons);
  // @ts-ignore The public functions are deliberately rebound to native forwarding facades.
  validTranscriptEntry = (speaker: unknown, text: unknown, timestamp: unknown) => __storeDataNative.validTranscriptEntry(speaker, text, timestamp);
}/** Pure data operations shared by the persistent stores. Filesystem, clocks and ICU stay in Node. */
export function mergeMemoryLists(previous: string[], current: string[]): string[] {
  const combined = [...previous, ...current];
  const distinct = [...new Set(combined)];
  return distinct.slice(-12);
}

export function preferredMemorySummary(current: string, previous: string): string {
  return current || previous;
}

export function archiveText(text: string): string {
  return text.slice(0, 300);
}

export function storedStringTail(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  const strings = value.filter((item): item is string => typeof item === 'string');
  return strings.slice(-12);
}

export function preservedProgressKeys(
  keys: string[], ids: string[], texts: string[], priorIds: string[], priorTexts: string[],
): string[] {
  return keys.filter(key => ids.some((id, index) => id === key &&
    priorIds.some((priorId, priorIndex) => priorId === key && priorTexts[priorIndex] === texts[index])));
}

export function captureGapCoverage(
  channels: string[], starts: number[], ends: number[], reasons: string[],
): string {
  const entries = channels.map((channel, index) =>
    `${channel}: ${starts[index]}–${ends[index]}, ${reasons[index]}`);
  return 'Captura incompleta: ' + channels.length +
    ' intervalo(s) con pérdida o resultado incierto. ' + entries.join('; ');
}

export function validTranscriptEntry(speaker: unknown, text: unknown, timestamp: unknown): boolean {
  const speakerIsString = typeof speaker === 'string';
  const textIsString = typeof text === 'string';
  const timestampIsFinite = Number.isFinite(timestamp);
  return speakerIsString && textIsString && timestampIsFinite;
}
