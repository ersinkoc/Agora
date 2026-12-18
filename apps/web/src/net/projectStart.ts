// docs/ux/sidebar-projects.md, "Start an agent in a project with one click": the project's usual agent (the kind last started there, on
// the machine last used for it, in the project's folder), kept on this device only (a habit of the device, as launch settings are), and
// what the + on a project row does with it. Pure, but for the small store.
//
// + starts at once only when everything is known: a usual kind, an online machine of the project and its folder there. The first time
// in a project it opens the start window filled in instead; the caller also opens it when the machine no longer finds the folder, does
// not trust this device or lacks the kind. A machine that is offline gives way to another online machine of the project, named; with
// none, + is off and the row says which machine is offline.
import { useSyncExternalStore } from 'react';
import { projectIdOk, type ProjectFolderRef } from './projectList';
import { hasHidden } from './hidden';
import { sameProject } from '../terminal/typingGrant';

export const STORAGE_KEY = 'agora.project-starts.v1';
/** The most projects remembered; the oldest go first. */
export const MAX_REMEMBERED = 200;
const MAX_NODE = 256;
const MAX_KIND = 64;
const MAX_PATH_BYTES = 4096;

/** The usual agent of a project on this device. */
export interface UsualStart { node: string; kind: string; path: string; at: number }

type KV = Pick<Storage, 'getItem' | 'setItem'>;
const storage = (): KV | undefined => {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
};
const isObject = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const bytes = (s: string) => new TextEncoder().encode(s).length;
// eslint-disable-next-line no-control-regex
const oneLine = (s: unknown, max: number): s is string => typeof s === 'string' && s.length > 0 && bytes(s) <= max && !/[\u0000-\u001f\u007f-\u009f]/.test(s) && !hasHidden(s);
// A kind is the machine's id for it, a plain token (as the start window signs it).
const kindOk = (k: unknown): k is string => typeof k === 'string' && k.length <= MAX_KIND && /^[a-z0-9][a-z0-9._-]*$/.test(k);

function startOf(v: unknown): UsualStart | undefined {
  if (!isObject(v) || !oneLine(v.node, MAX_NODE) || !kindOk(v.kind) || !oneLine(v.path, MAX_PATH_BYTES)) return undefined;
  const at = Number(v.at);
  return { node: v.node, kind: v.kind, path: v.path, at: Number.isFinite(at) && at > 0 ? Math.floor(at) : 0 };
}

/** What this device remembers, every entry checked again; anything unreadable is nothing remembered. */
export function readStarts(text: string | null | undefined): Map<string, UsualStart> {
  const out = new Map<string, UsualStart>();
  try {
    const parsed: unknown = text ? JSON.parse(text) : {};
    if (!isObject(parsed)) return out;
    for (const [id, v] of Object.entries(parsed)) {
      const s = startOf(v);
      if (s && projectIdOk(id)) out.set(id, s);
    }
  } catch { /* nothing remembered */ }
  return out;
}

let version = 0;
const listeners = new Set<() => void>();
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
let cached: { version: number; starts: Map<string, UsualStart> } | undefined;

function load(kv: KV | undefined): Map<string, UsualStart> {
  try { return readStarts(kv?.getItem(STORAGE_KEY)); } catch { return new Map(); }
}

/** Remembers a start that went through in `projectId`: it becomes the project's usual agent. */
export function rememberProjectStart(projectId: string, start: Omit<UsualStart, 'at'>, kv: KV | undefined = storage(), now = Date.now()) {
  const s = startOf({ ...start, at: now });
  if (!s || !projectIdOk(projectId)) return;
  const all = load(kv);
  for (const id of [...all.keys()]) if (sameProject(id, projectId)) all.delete(id);
  all.set(projectId, s);
  const kept = [...all.entries()].sort((a, b) => a[1].at - b[1].at).slice(-MAX_REMEMBERED);
  try { kv?.setItem(STORAGE_KEY, JSON.stringify(Object.fromEntries(kept))); } catch { /* full or blocked: remembered for nothing */ }
  version++;
  cached = undefined;
  for (const l of listeners) l();
}

/** The usual agent of `projectId` on this device, if one was started there. */
export const usualStartOf = (projectId: string, kv: KV | undefined = storage()): UsualStart | undefined => {
  const all = load(kv);
  const direct = all.get(projectId);
  if (direct) return direct;
  for (const [id, start] of all) if (sameProject(id, projectId)) return start;
  return undefined;
};

const snapshot = () => {
  if (!cached || cached.version !== version) cached = { version, starts: load(storage()) };
  return cached.starts;
};
const EMPTY = new Map<string, UsualStart>();
/** Every project's usual agent, re-read when this device starts one. */
export const useUsualStarts = (): ReadonlyMap<string, UsualStart> => useSyncExternalStore(subscribe, snapshot, () => EMPTY);

/** Where a project is: a machine and its folder there. */
export type ProjectPlace = ProjectFolderRef;

/**
 * The project's places, each machine once, in this order: the folders the machines report for it (`known`), the folders it was added
 * from, then the folder of its usual agent. The first folder named for a machine wins.
 */
export function placesOf(projectId: string, known: readonly { node: string; projectId: string; path?: string }[], added: readonly ProjectFolderRef[], usual?: UsualStart): ProjectPlace[] {
  const out: ProjectPlace[] = [];
  const add = (node: string, path: string | undefined) => {
    if (node && path && !out.some((p) => p.node === node)) out.push({ node, path });
  };
  for (const k of known) if (sameProject(k.projectId, projectId)) add(k.node, k.path);
  for (const f of added) add(f.node, f.path);
  if (usual) add(usual.node, usual.path);
  return out;
}

/** What + on a project row does. */
export type PlusPlan =
  /** Starts the usual kind there at once; `instead` names the usual machine when it is offline and another one is used. */
  | { act: 'start'; node: string; kind: string; path: string; instead?: string }
  /** Opens the start window, filled in with this machine and folder when there is one. */
  | { act: 'window'; node?: string; path?: string }
  /** Off: every machine of the project is offline; `offline` is the one to name. */
  | { act: 'off'; offline: string };

/** The plan for +, from the project's places, its usual agent and which machines are online now. */
export function plusPlan(places: readonly ProjectPlace[], usual: UsualStart | undefined, online: (node: string) => boolean): PlusPlan {
  const live = places.filter((p) => online(p.node));
  if (!usual) {
    if (live[0]) return { act: 'window', node: live[0].node, path: live[0].path };
    return places[0] ? { act: 'off', offline: places[0].node } : { act: 'window' };
  }
  if (online(usual.node)) {
    const here = places.find((p) => p.node === usual.node);
    return { act: 'start', node: usual.node, kind: usual.kind, path: here?.path ?? usual.path };
  }
  const other = live.find((p) => p.node !== usual.node);
  if (other) return { act: 'start', node: other.node, kind: usual.kind, path: other.path, instead: usual.node };
  return { act: 'off', offline: usual.node };
}
