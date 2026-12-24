// The names a person gave agents in this window (the pencil on a row of the agent list, F2 on a row). A name is this viewer's own
// label, like the group choice: kept in this browser and, through the hub, on the person's other devices (ADR-0140,
// `agentNamesSync.ts`), never sent to a machine or another agent. Every place the window names an agent (the list, tabs, tiles, cards,
// the team chat, the board) shows it, because `tiles()` applies it. Storage that is blocked or full only means the names hold for
// this visit.
//
// The value, format 1 (JSON): { "v": 1, "names": { "<node>/<agent>": { "name", "at" } } }. `at` is when it was set (ms), so two devices
// take the newer of two; an empty `name` is a mark that the name was cleared (or the agent forgotten) at `at`, so the clearing reaches
// the other devices instead of the name coming back from them. The oldest entries, marks included, go first past `MAX_AGENT_NAMES`.
import { tabList } from './tabList';
import { useSyncExternalStore } from 'react';
import { plainText } from './agentKinds';

const KEY = 'agora.agentNames.v1';
/** The longest name kept (characters); longer text is cut. */
export const MAX_AGENT_NAME = 40;
/** The most names kept; setting one more forgets the oldest. */
export const MAX_AGENT_NAMES = 500;
/** The longest key kept: a node id (64) + "/" + an agent id (256). */
export const MAX_AGENT_KEY = 64 + 1 + 256;

/** A name, or with `name` empty a mark that it was cleared at `at`. */
export interface Entry { name: string; at: number }
export type Names = ReadonlyMap<string, Entry>;

export const namesTab = tabList(KEY);
let current: Names | undefined;
let version = 0;

/** A name as it is kept: one line of plain text, at most `MAX_AGENT_NAME` characters; empty means "no name of my own". */
export const cleanAgentName = (raw: string): string => plainText(raw, MAX_AGENT_NAME);

export function parseAgentNames(raw: unknown): Map<string, Entry> {
  const out = new Map<string, Entry>();
  if (typeof raw !== 'string') return out;
  let data: unknown;
  try { data = JSON.parse(raw); } catch { return out; }
  if (!data || typeof data !== 'object' || (data as { v?: unknown }).v !== 1) return out;
  const names = (data as { names?: unknown }).names;
  if (!names || typeof names !== 'object') return out;
  for (const [id, e] of Object.entries(names as Record<string, unknown>)) {
    if (!e || typeof e !== 'object' || id.length > MAX_AGENT_KEY) continue;
    const raw = (e as Entry).name;
    if (typeof raw !== 'string') continue;
    const name = cleanAgentName(raw);
    const at = Number((e as Entry).at);
    // A mark is an empty name as written; a name that cleans to nothing is left out.
    if (name || raw === '') out.set(id, { name, at: Number.isFinite(at) && at > 0 ? at : 0 });
  }
  return trim(out);
}

export function trimAgentNames(m: Map<string, Entry>): Map<string, Entry> {
  if (m.size <= MAX_AGENT_NAMES) return m;
  return new Map([...m.entries()].sort((a, b) => b[1].at - a[1].at || (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0)).slice(0, MAX_AGENT_NAMES));
}
const trim = trimAgentNames;

function load(kv: Pick<Storage, 'getItem'> | undefined = storage()): Names {
  if (current) return current;
  current = parseAgentNames(namesTab.read(kv));
  return current;
}

export function latestNames(kv: Pick<Storage, 'getItem'> | undefined = storage()): Names {
  const held = load(kv);
  const raw = namesTab.changed(kv);
  if (raw === undefined) return held;
  // Keep the names store independent of the hub sync engine. At equal times the stored name wins.
  const next = new Map(held);
  for (const [id, entry] of parseAgentNames(raw)) if (entry.at >= (held.get(id)?.at ?? 0)) next.set(id, entry);
  current = trim(next);
  version++;
  for (const l of listeners) l();
  return current;
}

function save(next: Map<string, Entry>, kv: Pick<Storage, 'setItem' | 'removeItem'> | undefined) {
  current = trim(next);
  version++;
  namesTab.write(kv, current.size ? JSON.stringify({ v: 1, names: Object.fromEntries(current) }) : null);
  for (const l of listeners) l();
}

/** The name the person gave this agent, if any. */
export const agentNameOf = (id: string): string | undefined => load().get(id)?.name || undefined;

/** Names an agent; an empty or blank name gives it back its automatic one (and leaves a mark, so the other devices clear it too). */
export function setAgentName(id: string, raw: string, kv: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'> | undefined = storage(), now = Date.now()) {
  const name = cleanAgentName(raw);
  const next = new Map(latestNames(kv));
  const had = next.get(id);
  // Every set refreshes `at`, including a repeat of the same word or clear: `at` is when it was set, and an older remote entry
  // must not win. An agent with no name and no mark has nothing to repeat.
  if (!name && !had) return;
  next.delete(id);
  next.set(id, { name, at: now });
  save(next, kv);
}

/** Forgets the names of agents that were removed from the list (a mark each, so the other devices forget them too). */
export function forgetAgentNames(ids: readonly string[], kv: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'> | undefined = storage(), now = Date.now()) {
  const names = latestNames(kv);
  if (!ids.some((id) => names.get(id)?.name)) return;
  const next = new Map(names);
  for (const id of ids) if (next.get(id)?.name) { next.delete(id); next.set(id, { name: '', at: now }); }
  save(next, kv);
}

/** Every name and mark this browser keeps (ADR-0140 sync). */
export const agentNamesSnapshot = (): Names => load();

/** Takes what a sync with the hub settled on: the names and marks this browser keeps from now on. */
export function applyAgentNames(names: ReadonlyMap<string, Entry>, kv: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'> | undefined = storage()) {
  save(new Map(names), kv);
}

const listeners = new Set<() => void>();
const subscribe = (cb: () => void) => { listeners.add(cb); return () => { listeners.delete(cb); }; };
/** Calls `cb` whenever a name or mark changes here (a rename, a sync). */
export const subscribeAgentNames = subscribe;
/** A number that changes whenever a name does: a dependency for what is built from `tiles()`. */
export const useAgentNamesVersion = (): number => useSyncExternalStore(subscribe, () => { load(); return version; }, () => 0);

// For tests: forget what this visit held.
export const resetAgentNames = () => { current = undefined; version++; };

function storage(): Storage | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}

/** Gives tiles built without `tiles()` (the demo) the names the person chose. `_version` only ties a memo to the names. */
export function withOwnNames<T extends { id: string; name: string; autoName?: string }>(list: readonly T[], _version?: number): T[] {
  return list.map((a) => { const own = agentNameOf(a.id); return own ? { ...a, name: own, autoName: a.autoName ?? a.name } : a; });
}
