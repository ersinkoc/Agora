// ADR-0039 Amendment E: downloading a refused board's saved copy. The hub sends the kept record in chunks (`BoardRecover` EXPORT, at
// most 512 KiB each); the window joins them, and keeps the file only when its length and SHA-256 are the ones the hub named. Every
// chunk names the whole record's length and hash, so a record that changes during the download (another window reset it) is noticed.
// Pure except `sha256Hex`, which asks the browser's crypto, and `boardRecoverApi`, which sends the commands.
import { agora } from '../gen/agora.js';
import type { Live } from './live';
import { num } from './view';

/** The hub offers it only to the windows of the owner of the whole hub (its `Welcome`); no other window shows recovery. */
export const BOARD_RECOVER_CAPABILITY = 'board.recover.v1';

/** ADR-0039 Amendment F: the hub offers it to every window; it lets a member, a viewer or a scoped owner ask whether a board is refused. */
export const BOARD_RECOVER_NOTICE_CAPABILITY = 'board.recover.notice.v1';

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
/** The published EXPORT limits (ADR-0039): one answer is at most 512 KiB, and 2048 answers carry at most 1 GiB. */
const CHUNK_BYTES = 512 * 1024;
const MAX_CHUNKS = 2048;
const MAX_RECORD_BYTES = CHUNK_BYTES * MAX_CHUNKS;

/** Takes the answer to the EXPORT asked at `download.offset`. The record is complete when `nextOffset` is 0. */
export function addChunk(download: Download, answer: RecoverChunk): Step {
  const total = num(answer.totalBytes);
  const sha256 = answer.sha256 ?? '';
  const chunk = answer.chunk ?? new Uint8Array();
  const next = num(answer.nextOffset);
  if (!HEX64.test(sha256) || !Number.isSafeInteger(total) || total < 0 || total > MAX_RECORD_BYTES || chunk.length > CHUNK_BYTES) {
    return { kind: 'fault', fault: 'broken' };
  }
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

/** What STATUS says of a refused board: the kept record's length and SHA-256 (lowercase hex). */
export interface SavedCopy { totalBytes: number; sha256: string }

/** A finished download: the verified record, or why there is none (`unverified`: the joined bytes are not the record the hub named). */
export type Fetched = { kind: 'done'; bytes: Uint8Array; sha256: string } | { kind: 'fault'; fault: DownloadFault | 'unverified' };

/** What RESET answers: how many set-aside copies of this project's board the hub now keeps, and when this one was set aside. */
export interface ResetDone { keptCopies: number; setAsideAtMs: number }

export interface BoardRecoverApi {
  /** The project's refused board, or undefined while its board reads or it has no saved copy (`board.recover_not_needed`). */
  status: (projectId: string) => Promise<SavedCopy | undefined>;
  download: (projectId: string) => Promise<Fetched>;
  /** `sha256`: the hash of the download the owner just saved, so a record they did not download is never set aside. */
  reset: (projectId: string, sha256: string) => Promise<ResetDone>;
}

const Action = agora.v1.BoardRecoverAction;

/** The owner's recovery commands, only when the hub offers them; undefined otherwise (a member, a viewer, a scoped owner, an older hub). */
export function boardRecoverApi(command: Live['command'], caps: readonly string[]): BoardRecoverApi | undefined {
  if (!caps.includes(BOARD_RECOVER_CAPABILITY)) return undefined;
  const ask = async (boardRecover: agora.v1.BoardRecover.$Properties) => {
    const ok = await command('', { boardRecover });
    if (!ok.boardRecover) throw new Error();
    return ok.boardRecover;
  };
  return {
    status: async (projectId) => {
      try {
        const r = await ask({ projectId, action: Action.BOARD_RECOVER_ACTION_STATUS });
        const sha256 = r.sha256 ?? '';
        return HEX64.test(sha256) ? { totalBytes: num(r.totalBytes), sha256 } : undefined;
      } catch (e) {
        if ((e as { code?: string })?.code === 'board.recover_not_needed') return undefined;
        throw e;
      }
    },
    download: async (projectId) => {
      let d = startDownload();
      for (let i = 0; i < MAX_CHUNKS; i++) {
        const step = addChunk(d, await ask({ projectId, action: Action.BOARD_RECOVER_ACTION_EXPORT, offset: d.offset }));
        if (step.kind === 'fault') return step;
        if (step.kind === 'done') return (await verified(step)) ? step : { kind: 'fault', fault: 'unverified' };
        d = step.download;
      }
      return { kind: 'fault', fault: 'broken' };
    },
    reset: async (projectId, sha256) => {
      const r = await ask({ projectId, action: Action.BOARD_RECOVER_ACTION_RESET, expectedSha256: sha256 });
      return { keptCopies: r.keptCopies ?? 0, setAsideAtMs: num(r.setAsideAtMs) };
    },
  };
}

/** The locale key for a refused recovery command; the window's general sentence for any other. */
export function recoverErrorKey(error: unknown): string {
  switch ((error as { code?: string })?.code) {
    case 'board.recover_mismatch': return 'board-recover-mismatch';
    case 'board.recover_not_needed': return 'board-recover-not-needed';
    case 'auth.forbidden': return 'board-recover-forbidden';
    default: return 'board-recover-failed';
  }
}

/** What a window that is not the unscoped owner's can ask of a hub board: only whether its saved copy could not be read. */
export interface BoardNoticeApi {
  /** True while the hub says `board.unavailable` for this project; false for `board.recover_not_needed`, a refusal, an older hub or no answer. */
  unreadable: (projectId: string) => Promise<boolean>;
}

/** ADR-0039 Amendment F: the existence-only question, for a window that cannot recover the board itself (the owner's has `boardRecoverApi`). */
export function boardNoticeApi(command: Live['command'], caps: readonly string[]): BoardNoticeApi | undefined {
  if (!caps.includes(BOARD_RECOVER_NOTICE_CAPABILITY) || caps.includes(BOARD_RECOVER_CAPABILITY)) return undefined;
  return {
    unreadable: async (projectId) => {
      try {
        await command('', { boardRecover: { projectId, action: Action.BOARD_RECOVER_ACTION_STATUS } });
        return false;
      } catch (e) {
        return (e as { code?: string })?.code === 'board.unavailable';
      }
    },
  };
}
