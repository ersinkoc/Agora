// ADR-0157: the projects a person keeps in the left list: the ones they added (with the folders they added them from), which are pinned,
// and the ones they took out. It is the person's own view: it changes no folder, board, team or agent, and no machine learns of it.
// Kept in this browser (`agora.projects.v1`) and, once the hub keeps the key `projects` (t-2305), on the person's other devices too, with
// the same value. Storage that is blocked or full only means the list holds for this visit.
//
// The value, format 1 (JSON, projects in id order so the same list gives the same bytes on every device):
//   { "agora-projects": 1, "projects": { "<project id>": { "name", "folders": [{ "node", "path" }], "pinned", "at", "removed"? } } }
// `at` is when the entry last changed (ms), so two devices take the newer of two. `"removed": true` is a mark that the person took the
// project out of their list at `at`, so the removal reaches the other devices instead of the project coming back from them. Every entry
// is checked again on read, as a name typed in the list is; unknown fields are kept as they were.
import { tabList } from './tabList';
import { useSyncExternalStore } from 'react';
import { plainText } from './agentKinds';
import { hasHidden } from './hidden';
import { foldProjectEntries, foldProjectId } from './projectIds';

export const STORAGE_KEY = 'agora.projects.v1';
export const FORMAT_KEY = 'agora-projects';
export const FORMAT = 1;
/** The longest project name kept (characters). */
export const MAX_PROJECT_NAME = 40;
/** The most folders kept per project. */
export const MAX_FOLDERS = 8;
/** The longest folder path kept (UTF-8 bytes). */
export const MAX_PATH_BYTES = 4096;
/** The most entries kept, marks included; past it the oldest marks go first, then the oldest entries. */
export const MAX_PROJECTS = 500;
/** The longest machine id kept. */
const MAX_NODE = 256;
/** The longest project id kept (UTF-8 bytes): a folder outside Git is named by its machine and path (`folder:<node>:<path>`). */
const MAX_ID_BYTES = MAX_PATH_BYTES + MAX_NODE + 64;

type Raw = Record<string, unknown>;
const isObject = (v: unknown): v is Raw => typeof v === 'object' && v !== null && !Array.isArray(v);

export interface ProjectFolderRef { node: string; path: string }
/** One project in the person's list, or with `removed` a mark that they took it out at `at`. */
export interface ProjectEntry {
  name: string;
  folders: ProjectFolderRef[];
  pinned: boolean;
  at: number;
  removed?: boolean;
  /** Fields this window does not know, written back as they were. */
  extra?: Raw;
}
export type ProjectList = ReadonlyMap<string, ProjectEntry>;
/** The list as read from a value: its entries and the value's own unknown top-level fields. */
export interface ReadList { projects: Map<string, ProjectEntry>; extra?: Raw }
export type ReadResult = { ok: true; list: ReadList } | { ok: false; newer: true };

/** A project's name as it is kept: one line of plain text, at most `MAX_PROJECT_NAME` characters. */
export const cleanProjectName = (raw: string): string => plainText(raw, MAX_PROJECT_NAME);

const bytes = (s: string) => new TextEncoder().encode(s).length;
// A folder path is a machine's answer, shown as text: one line, no hidden characters, within the bound; anything else is left out.
// eslint-disable-next-line no-control-regex
const pathOk = (p: unknown): p is string => typeof p === 'string' && p.length > 0 && bytes(p) <= MAX_PATH_BYTES && !/[\u0000-\u001f\u007f-\u009f]/.test(p) && !hasHidden(p);
/** A project id the list keeps: the machine's id for the folder as it gave it (spaces included), one line, within the bound. */
// eslint-disable-next-line no-control-regex
export const projectIdOk = (id: string) => id.length > 0 && bytes(id) <= MAX_ID_BYTES && !/[\u0000-\u001f\u007f-\u009f]/.test(id) && !hasHidden(id);
const idOk = projectIdOk;

function entryOf(e: unknown): ProjectEntry | undefined {
  if (!isObject(e)) return undefined;
  const at = Number(e.at);
  const when = Number.isFinite(at) && at > 0 ? Math.floor(at) : 0;
  const known = new Set(['name', 'folders', 'pinned', 'at', 'removed']);
  const unknown = Object.keys(e).filter((k) => !known.has(k)).sort();
  const extra = unknown.length > 0 ? { extra: Object.fromEntries(unknown.map((k) => [k, e[k]])) } : {};
  if (e.removed === true) return { name: '', folders: [], pinned: false, at: when, removed: true, ...extra };
  const name = typeof e.name === 'string' ? cleanProjectName(e.name) : '';
  const folders: ProjectFolderRef[] = [];
  for (const f of Array.isArray(e.folders) ? e.folders : []) {
    if (!isObject(f) || typeof f.node !== 'string' || !f.node || f.node.length > MAX_NODE || !pathOk(f.path)) continue;
    if (folders.some((x) => x.node === f.node && x.path === f.path)) continue;
    folders.push({ node: f.node, path: f.path });
    if (folders.length >= MAX_FOLDERS) break;
  }
  return { name, folders, pinned: e.pinned === true, at: when, ...extra };
}

/** Reads a value (the hub's or this browser's). Empty, or not this format at all, reads as nothing kept yet; a newer format is not read. Never throws. */
export function readProjectList(text: string | null | undefined): ReadResult {
  let value: unknown;
  try { value = text ? JSON.parse(text) : undefined; } catch { return { ok: true, list: { projects: new Map() } }; }
  if (!isObject(value)) return { ok: true, list: { projects: new Map() } };
  const format = value[FORMAT_KEY];
  if (typeof format !== 'number' || !Number.isInteger(format) || format < 1) return { ok: true, list: { projects: new Map() } };
  if (format > FORMAT) return { ok: false, newer: true };
  const projects = new Map<string, ProjectEntry>();
  if (isObject(value.projects)) {
    for (const [id, e] of Object.entries(value.projects)) {
      const entry = idOk(id) ? entryOf(e) : undefined;
      if (entry) projects.set(id, entry);
    }
  }
  const unknown = Object.keys(value).filter((k) => k !== FORMAT_KEY && k !== 'projects').sort();
  return { ok: true, list: { projects: trimProjectList(foldProjectEntries(projects)), ...(unknown.length > 0 ? { extra: Object.fromEntries(unknown.map((k) => [k, value[k]])) } : {}) } };
}

/** The value to keep: projects in id order, each entry's unknown fields as they were. */
export function projectListValue(projects: ProjectList, extra?: Raw): Raw {
  const sorted = [...projects.entries()].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
  return {
    [FORMAT_KEY]: FORMAT,
    projects: Object.fromEntries(sorted.map(([id, e]) => [id, e.removed
      ? { ...e.extra, removed: true, at: e.at }
      : { ...e.extra, name: e.name, folders: e.folders.map((f) => ({ node: f.node, path: f.path })), pinned: e.pinned, at: e.at }])),
    ...extra,
  };
}

/** At most `MAX_PROJECTS` entries: past it the oldest marks go first, then the oldest entries. */
export function trimProjectList(m: Map<string, ProjectEntry>): Map<string, ProjectEntry> {
  if (m.size <= MAX_PROJECTS) return m;
  const order = [...m.entries()].sort((a, b) => Number(!!b[1].removed) - Number(!!a[1].removed) || a[1].at - b[1].at || (a[0] < b[0] ? -1 : 1));
  const drop = new Set(order.slice(0, m.size - MAX_PROJECTS).map(([id]) => id));
  return new Map([...m].filter(([id]) => !drop.has(id)));
}

/** The union of this browser's list and the hub's: by project the later time, the hub's on a tie; every time cut back to `limit`. Pure. */
export function mergeProjectLists(local: ProjectList, remote: ProjectList, limit = Number.MAX_SAFE_INTEGER): Map<string, ProjectEntry> {
  const out = foldProjectEntries(local);
  for (const [id, entry] of out) {
    if (entry.at > limit) out.set(id, { ...entry, at: limit });
  }
  for (const [id, entry] of foldProjectEntries(remote)) {
    const at = Math.min(entry.at, limit);
    const mine = out.get(id);
    if (!mine || at >= mine.at) out.set(id, at === entry.at ? entry : { ...entry, at });
  }
  return trimProjectList(out);
}

// ---- this browser's copy ------------------------------------------------------------------------------------------------------------

type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
export const projectsTab = tabList(STORAGE_KEY);
let current: ReadList | undefined;
const listeners = new Set<() => void>();

function storage(): Storage | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}

function load(kv: Pick<Storage, 'getItem'> | undefined = storage()): ReadList {
  if (current) return current;
  const read = readProjectList(projectsTab.read(kv));
  // A newer format written by a newer window in this browser is left alone: this window keeps its own list for the visit only.
  current = read.ok ? read.list : { projects: new Map() };
  frozen = !read.ok;
  return current;
}
let frozen = false;

function latestProjects(kv: Pick<Storage, 'getItem'> | undefined = storage()): ReadList {
  const held = load(kv);
  const raw = projectsTab.changed(kv);
  if (raw === undefined) return held;
  const r = readProjectList(raw);
  if (!r.ok) { frozen = true; return held; }
  current = { ...held, ...r.list, projects: mergeProjectLists(held.projects, r.list.projects) };
  for (const l of listeners) l();
  return current;
}

function save(next: Map<string, ProjectEntry>, kv: KV | undefined) {
  current = { projects: trimProjectList(next), ...(current?.extra ? { extra: current.extra } : {}) };
  if (!frozen) projectsTab.write(kv, current.projects.size || current.extra ? JSON.stringify(projectListValue(current.projects, current.extra)) : null);
  for (const l of listeners) l();
}

/** The person's list as this browser keeps it, marks included. */
export const projectListSnapshot = (kv?: Pick<Storage, 'getItem'>): ProjectList => latestProjects(kv ?? storage()).projects;

/**
 * Adds a project (or adds a folder to one already in the list), as the person chose it on a machine: `id` is the machine's answer for
 * the folder (`DirectoryInfo.project_id`). Adding a project that was removed takes the mark away. `pin` pins it; leaving it out keeps
 * the project's pin as it was.
 */
export function addProject(id: string, name: string, folder: ProjectFolderRef, pin?: boolean, kv: KV | undefined = storage(), now = Date.now()) {
  if (!idOk(id) || !pathOk(folder.path) || !folder.node) return;
  id = foldProjectId(id);
  const projects = latestProjects(kv).projects;
  const had = projects.get(id);
  const kept = had && !had.removed ? had : undefined;
  const folders = [folder, ...(kept?.folders ?? []).filter((f) => f.node !== folder.node || f.path !== folder.path)].slice(0, MAX_FOLDERS);
  const next = new Map(projects);
  next.set(id, { name: cleanProjectName(name) || kept?.name || '', folders, pinned: pin ?? kept?.pinned ?? false, at: now, ...(had?.extra ? { extra: had.extra } : {}) });
  save(next, kv);
}

/** Takes a project out of the person's list: a mark, so their other devices take it out too. Files, agents and the board stay. */
export function removeProject(id: string, kv: KV | undefined = storage(), now = Date.now()) {
  if (!idOk(id)) return;
  id = foldProjectId(id);
  const projects = latestProjects(kv).projects;
  const had = projects.get(id);
  if (had?.removed) return;
  const next = new Map(projects);
  next.set(id, { name: '', folders: [], pinned: false, at: now, removed: true, ...(had?.extra ? { extra: had.extra } : {}) });
  save(next, kv);
}

/** Pins or unpins a project, adding it to the list when it was shown only because an agent runs in it. */
export function pinProject(id: string, pinned: boolean, name = '', kv: KV | undefined = storage(), now = Date.now()) {
  if (!idOk(id)) return;
  id = foldProjectId(id);
  const projects = latestProjects(kv).projects;
  const had = projects.get(id);
  if (had && !had.removed && had.pinned === pinned) return;
  const kept = had && !had.removed ? had : undefined;
  const next = new Map(projects);
  next.set(id, { name: kept?.name || cleanProjectName(name), folders: kept?.folders ?? [], pinned, at: now, ...(had?.extra ? { extra: had.extra } : {}) });
  save(next, kv);
}

/** Puts back an entry as it was before a removal (Undo), as a new change. */
export function restoreProject(id: string, entry: ProjectEntry | undefined, kv: KV | undefined = storage(), now = Date.now(), name = '') {
  if (!idOk(id)) return;
  id = foldProjectId(id);
  const next = new Map(latestProjects(kv).projects);
  if (entry && !entry.removed) next.set(id, { ...entry, at: now });
  // An Undo of a project that was only shown because an agent runs in it puts it in the list (t-5494): an entry newer than the mark.
  // Leaving no entry would not undo it once the mark reached the hub, whose copy would come back with the next sync. Its name stays
  // the one its agents give it. A project no agent runs in has none to give (t-10945), so the name the window showed it by (`name`; the
  // caller passes one only then) is kept, and the left list does not fall back to the project's id.
  else if (!entry) next.set(id, { name: cleanProjectName(name), folders: [], pinned: false, at: now });
  else next.set(id, { name: '', folders: [], pinned: false, at: now, removed: true });
  save(next, kv);
}

/**
 * Puts a removed project back in the list (t-5494, Board's Removed group): an entry of its own, newer than the mark, so the person's
 * other devices take it back too. Deleting the mark would not: the hub's copy of the mark would come back with the next sync.
 */
export function putBackProject(id: string, name: string, kv: KV | undefined = storage(), now = Date.now()) {
  if (!idOk(id)) return;
  id = foldProjectId(id);
  const projects = latestProjects(kv).projects;
  const had = projects.get(id);
  if (had && !had.removed) return;
  const next = new Map(projects);
  next.set(id, { name: cleanProjectName(name), folders: [], pinned: false, at: now, ...(had?.extra ? { extra: had.extra } : {}) });
  save(next, kv);
}

/** Takes what a sync with the hub settled on (t-2305): the list this browser keeps from now on. */
export function applyProjectList(projects: ProjectList, kv: KV | undefined = storage()) {
  save(foldProjectEntries(projects), kv);
}

const subscribe = (cb: () => void) => { listeners.add(cb); return () => { listeners.delete(cb); }; };
/** Calls `cb` whenever the list changes here (an add, a removal, a pin, a sync). */
export const subscribeProjectList = subscribe;
/** The person's list, kept current. */
export const useProjectList = (): ProjectList => useSyncExternalStore(subscribe, () => load().projects, () => EMPTY);
const EMPTY: ProjectList = new Map();

// For tests: forget what this visit held.
export const resetProjectList = () => { current = undefined; frozen = false; };

/** The saved entry for either spelling of a moved project. */
export function projectListEntry(list: ProjectList, projectId: string): ProjectEntry | undefined {
  const id = foldProjectId(projectId);
  const canonical = list.get(id);
  if (canonical) return canonical;
  for (const [key, entry] of list) {
    if (foldProjectId(key) === id) return entry;
  }
}

/** True when the project is marked removed in `list`. */
export const isProjectRemoved = (list: ProjectList, projectId: string): boolean =>
  !!projectListEntry(list, projectId)?.removed;

/** How many running agents belong to a project (supports both id: and local: keys). */
export const runningInProject = (
  fleet: readonly { closed?: boolean; projectId?: string; machineId?: string; machine?: string; workspace?: string }[],
) => (id: string) => {
  const key = foldProjectId(id);
  return fleet.filter((a) => !a.closed && a.projectId !== undefined && foldProjectId(a.projectId) === key).length;
};

/** True when a project has no running agent, no open/claimed/review task, and no workspace on a connected machine. */
export function isQuietProject(
  projectId: string,
  fleet: readonly { closed?: boolean; projectId?: string }[],
  boards: readonly { projectId: string; tasks: readonly { status: string }[]; folders: readonly { nodeId: string }[] }[],
  onlineNodes: ReadonlySet<string>,
): boolean {
  const key = foldProjectId(projectId);
  if (fleet.some((a) => !a.closed && a.projectId !== undefined && foldProjectId(a.projectId) === key)) return false;
  for (const b of boards) {
    if (foldProjectId(b.projectId) !== key) continue;
    if (b.tasks.some((t) => t.status !== 'done')) return false;
    if (b.folders.some((f) => onlineNodes.has(f.nodeId))) return false;
  }
  return true;
}
