// ADR-0171 (t-5890 step 3): a new folder and a repository clone from the Start an agent dialog. The window signs exactly what it asks
// for (`folder-create-v1`, `repo-clone-v1`; vectors in schema/fixtures/signing/, shared with the node), the machine checks and does
// it; a clone's progress lines come to the windows of the person who started it only (frame kind 9) and its end is the event
// `RepoCloneFinished`. A running clone is remembered for this tab (sessionStorage), so a reload shows it again with its Stop (t-6143).
import type { agora } from '../gen/agora.js';
import { toHex, type Device } from './approval';

/** The capabilities a machine offers while its policy allows each (`MachineModel.makesFolders`, `clones`). */
export const FOLDER_CREATE_CAPABILITY = 'files.folder_create.v1';
export const GIT_CLONE_CAPABILITY = 'git.clone.v1';

const utf8 = new TextEncoder();
/** `F(x)`: the decimal UTF-8 byte length, `:`, then `x`. */
const field = (x: string) => `${utf8.encode(x).length}:${x}`;

/** `folder-create-v1`, one NUL byte, then F(node) F(parent) F(name) F(nonce) F(expiry). */
export function folderCreateMessage(node: string, parent: string, name: string, nonce: string, expires: number): Uint8Array {
  return utf8.encode('folder-create-v1\0' + [node, parent, name, nonce, String(expires)].map(field).join(''));
}

export interface CloneAsk { address: string; parent: string; name: string; branch: string; submodules: boolean }

/** `repo-clone-v1`, one NUL byte, then F(node) F(address) F(parent) F(name) F(branch) F(submodules) F(nonce) F(expiry). */
export function repoCloneMessage(node: string, ask: CloneAsk, nonce: string, expires: number): Uint8Array {
  const parts = [node, ask.address, ask.parent, ask.name, ask.branch, ask.submodules ? '1' : '0', nonce, String(expires)];
  return utf8.encode('repo-clone-v1\0' + parts.map(field).join(''));
}

async function sign(device: Device, message: Uint8Array, nonce: string, expiresAtMs: number) {
  const signature = new Uint8Array(await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, device.keys.privateKey, message as BufferSource));
  return { deviceId: device.id, nonce, expiresAtMs, signature };
}

const fresh = () => ({ nonce: toHex(crypto.getRandomValues(new Uint8Array(16))), expiresAtMs: Date.now() + 120_000 });

export async function signFolderCreate(device: Device, node: string, parent: string, name: string) {
  const { nonce, expiresAtMs } = fresh();
  return sign(device, folderCreateMessage(node, parent, name, nonce, expiresAtMs), nonce, expiresAtMs);
}

export async function signRepoClone(device: Device, node: string, ask: CloneAsk) {
  const { nonce, expiresAtMs } = fresh();
  return sign(device, repoCloneMessage(node, ask, nonce, expiresAtMs), nonce, expiresAtMs);
}

/** The folder name a clone gets when none is typed: the address's last part without `.git` (the machine decides; this is the hint). */
export function repoName(address: string): string {
  const last = address.trim().replace(/[/\\]+$/, '').split(/[/:\\]/).pop() ?? '';
  return last.endsWith('.git') ? last.slice(0, -4) : last;
}

/** The host of a normalized address (`https://host/…`, `ssh://user@host/…`, `user@host:path`), for `git.clone_auth`. */
export function hostOf(address: string): string {
  const url = /^[a-z]+:\/\/(?:[^@/]*@)?(\[[^\]]*\]|[^/:]+)/i.exec(address);
  if (url) return url[1] ?? '';
  const scp = /^(?:[^@:/]*@)?(\[[^\]]*\]|[^:/]+):/.exec(address);
  return scp?.[1] ?? '';
}

/** Where one clone stands, as this window knows it. `error` is a stable code with its parameters, translated when shown. */
export interface CloneState {
  node: string;
  cloneId: string;
  path: string;
  line: string;
  percent: number;
  done: boolean;
  error?: { code: string; params: Record<string, string> };
  /** What was asked, so the box shows it again after a reload. */
  ask?: CloneAsk;
  /** Brought back from this tab's storage after a reload: the clone may have ended meanwhile, unseen. */
  restored?: boolean;
}

/** How long a running clone is remembered: the machine's 30-minute limit and a margin, as the hub follows it. */
export const CLONE_KEEP_MS = 35 * 60 * 1000;

/** Where running clones are remembered (sessionStorage in the window). */
export type CloneStore = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;

interface KeptClone { node: string; cloneId: string; path: string; ask?: CloneAsk; at: number }

const text = (v: unknown, max: number) => (typeof v === 'string' && v.length <= max ? v : undefined);

/** One remembered clone, or nothing for anything else: the storage is this tab's, but still read as data. */
function keptClone(v: unknown): KeptClone | undefined {
  if (typeof v !== 'object' || v === null) return undefined;
  const r = v as Record<string, unknown>;
  const node = text(r.node, 128), cloneId = text(r.cloneId, 64), path = text(r.path, 4096);
  if (!node || !cloneId || path === undefined || typeof r.at !== 'number') return undefined;
  const a = r.ask as Record<string, unknown> | undefined;
  const ask = a && typeof a === 'object' ? {
    address: text(a.address, 2048) ?? '', parent: text(a.parent, 4096) ?? '', name: text(a.name, 255) ?? '',
    branch: text(a.branch, 255) ?? '', submodules: a.submodules === true,
  } : undefined;
  return { node, cloneId, path, ask, at: r.at };
}

/** The clones this window started, fed by the link (progress frames and the ending events). Running ones are also remembered in
 *  `store` under `storeKey`, for a reload of this tab, until each ends or [`CLONE_KEEP_MS`] passes. */
export class CloneBoard {
  private readonly states = new Map<string, CloneState>();
  private readonly watchers = new Map<string, Set<(s: CloneState) => void>>();
  private static key(node: string, id: string) { return `${node}\0${id}`; }

  constructor(private readonly store?: CloneStore, private readonly storeKey = 'agora.clones', private readonly now = () => Date.now()) {
    for (const k of this.kept()) {
      this.states.set(CloneBoard.key(k.node, k.cloneId), { node: k.node, cloneId: k.cloneId, path: k.path, line: '', percent: 0, done: false, ask: k.ask, restored: true });
    }
  }

  /** A clone this window started (the machine's answer), with what was asked. */
  started(node: string, cloneId: string, path: string, ask?: CloneAsk): CloneState {
    const s: CloneState = { node, cloneId, path, line: '', percent: 0, done: false, ...(ask ? { ask } : {}) };
    this.states.set(CloneBoard.key(node, cloneId), s);
    this.keep([...this.kept().filter((k) => k.node !== node || k.cloneId !== cloneId), { node, cloneId, path, ask, at: this.now() }]);
    this.tell(s);
    return s;
  }

  /** The newest clone still running on `node` that this window knows. */
  running(node: string): CloneState | undefined {
    return [...this.states.values()].reverse().find((s) => s.node === node && !s.done);
  }

  /** A progress line (frame kind 9). A line for a clone this window did not start, or one already ended, is dropped. */
  progress(p: agora.v1.IRepoCloneProgress) {
    const s = this.states.get(CloneBoard.key(p.nodeId ?? '', p.cloneId ?? ''));
    if (!s || s.done) return;
    this.set({ ...s, line: p.line ?? '', percent: Math.min(100, Math.max(0, Number(p.percent ?? 0))) });
  }

  /** The machine's `RepoCloneFinished` (the event): an empty `errorCode` is a clone that finished. */
  finished(f: agora.v1.IRepoCloneFinished) {
    const s = this.states.get(CloneBoard.key(f.nodeId ?? '', f.cloneId ?? ''));
    if (!s || s.done) return;
    const code = f.errorCode ?? '';
    const params: Record<string, string> = { detail: f.detail ?? '', exit_code: String(f.exitCode ?? 0), path: f.path || s.path, host: hostOf(f.address ?? '') };
    this.unkeep(s.node, s.cloneId);
    this.set({ ...s, done: true, ...(f.path ? { path: f.path } : {}), ...(code ? { error: { code, params } } : { percent: 100 }) });
  }

  get(node: string, cloneId: string): CloneState | undefined { return this.states.get(CloneBoard.key(node, cloneId)); }

  /** Calls `on` at each change of that clone; returns the unsubscribe. */
  watch(node: string, cloneId: string, on: (s: CloneState) => void): () => void {
    const k = CloneBoard.key(node, cloneId);
    const set = this.watchers.get(k) ?? new Set();
    set.add(on);
    this.watchers.set(k, set);
    return () => { set.delete(on); if (set.size === 0) this.watchers.delete(k); };
  }

  /** Forgets a clone the window is done with. */
  forget(node: string, cloneId: string) { this.states.delete(CloneBoard.key(node, cloneId)); this.unkeep(node, cloneId); }

  /** The remembered running clones still within [`CLONE_KEEP_MS`] (anything unreadable is nothing). */
  private kept(): KeptClone[] {
    if (!this.store) return [];
    try {
      const all: unknown = JSON.parse(this.store.getItem(this.storeKey) ?? '[]');
      const since = this.now() - CLONE_KEEP_MS;
      return Array.isArray(all) ? all.slice(0, 16).map(keptClone).filter((k): k is KeptClone => !!k && k.at > since && k.at <= this.now() + 60_000) : [];
    } catch { return []; }
  }

  private keep(list: KeptClone[]) {
    if (!this.store) return;
    try {
      if (list.length === 0) this.store.removeItem(this.storeKey);
      else this.store.setItem(this.storeKey, JSON.stringify(list.slice(-16)));
    } catch { /* storage full or refused: a reload then forgets the clone, as before */ }
  }

  private unkeep(node: string, cloneId: string) {
    const kept = this.kept();
    const left = kept.filter((k) => k.node !== node || k.cloneId !== cloneId);
    if (left.length !== kept.length) this.keep(left);
  }

  private set(s: CloneState) { this.states.set(CloneBoard.key(s.node, s.cloneId), s); this.tell(s); }
  private tell(s: CloneState) { for (const on of this.watchers.get(CloneBoard.key(s.node, s.cloneId)) ?? []) on(s); }
}

/** What the dialog asks the window to do on a machine (absent: the machine or this window cannot). */
export interface FolderActions {
  makeFolder?: (node: string, parent: string, name: string) => Promise<string>;
  clone?: (node: string, ask: CloneAsk) => Promise<{ cloneId: string; path: string }>;
  cancelClone?: (node: string, cloneId: string) => Promise<void>;
  board?: CloneBoard;
}
