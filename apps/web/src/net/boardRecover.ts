// ADR-0039 Amendment E: downloading a refused board's saved copy. The hub sends the kept record in chunks (`BoardRecover` EXPORT, at
// most 512 KiB each); the window joins them, and keeps the file only when its length and SHA-256 are the ones the hub named. Every
// chunk names the whole record's length and hash, so a record that changes during the download (another window reset it) is noticed.
// Pure except `sha256Hex`, which asks the browser's crypto.
import { num } from './view';

/** A uint64 as the generator gives it (number, Long or bigint). */
type Num = Parameters<typeof num>[0];

/** One EXPORT answer (`BoardRecoverResult`), as the generated type gives it. */
export interface RecoverChunk {
  totalBytes?: Num;
  sha256?: string | null;
  chunk?: Uint8Array | null;
  nextOffset?: Num;
}

/** A download under way: the next offset to ask for and what came so far. */
export interface Download {
  readonly offset: number;
  readonly totalBytes?: number;
  readonly sha256?: string;
  readonly parts: readonly Uint8Array[];
}

/** Why a download stopped: `changed` the record changed between chunks, `broken` an answer that cannot be part of it. */
export type DownloadFault = 'changed' | 'broken';

export type Step =
  | { kind: 'more'; download: Download }
  | { kind: 'done'; bytes: Uint8Array; sha256: string }
  | { kind: 'fault'; fault: DownloadFault };

export const startDownload = (): Download => ({ offset: 0, parts: [] });

const HEX64 = /^[0-9a-f]{64}$/;

/** Takes the answer to the EXPORT asked at `download.offset`. The record is complete when `nextOffset` is 0. */
export function addChunk(download: Download, answer: RecoverChunk): Step {
  const total = num(answer.totalBytes);
  const sha256 = answer.sha256 ?? '';
  const chunk = answer.chunk ?? new Uint8Array();
  const next = num(answer.nextOffset);
  if (!HEX64.test(sha256) || !Number.isSafeInteger(total)) return { kind: 'fault', fault: 'broken' };
  if (download.sha256 !== undefined && (download.sha256 !== sha256 || download.totalBytes !== total)) return { kind: 'fault', fault: 'changed' };
  const end = download.offset + chunk.length;
  if (end > total) return { kind: 'fault', fault: 'broken' };
  const parts = chunk.length ? [...download.parts, chunk] : download.parts;
  if (next === 0) {
    if (end !== total) return { kind: 'fault', fault: 'broken' };
    return { kind: 'done', bytes: join(parts, total), sha256 };
  }
  // A chunk that moves nothing forward, or skips bytes, would loop or lose part of the record.
  if (chunk.length === 0 || next !== end) return { kind: 'fault', fault: 'broken' };
  return { kind: 'more', download: { offset: next, totalBytes: total, sha256, parts } };
}

function join(parts: readonly Uint8Array[], total: number): Uint8Array {
  const out = new Uint8Array(total);
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

/** Whether the joined bytes are the record the hub named: the download is kept only then. */
export async function verified(done: { bytes: Uint8Array; sha256: string }): Promise<boolean> {
  return (await sha256Hex(done.bytes)) === done.sha256;
}

export async function sha256Hex(bytes: Uint8Array): Promise<string> {
  const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes as BufferSource));
  return Array.from(digest, b => b.toString(16).padStart(2, '0')).join('');
}

/** The saved copy's file name: the project's id made safe for a file name, and the record's first 12 hex digits. */
export function downloadName(projectId: string, sha256: string): string {
  const safe = projectId.replace(/[^A-Za-z0-9._-]+/g, '-').replace(/^[-.]+|-+$/g, '').slice(0, 80) || 'board';
  return `${safe}-board-${sha256.slice(0, 12)}.bin`;
}
