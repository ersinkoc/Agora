// What the owner said about which machines share one account (ADR-0156 Amendment A, t-10166): "These are one account" and "Not the same
// account", kept in this browser and, through the hub, on the person's other devices (`accountsSync.ts`, the `usage_accounts` setting).
// The machines' own readings fold machines by themselves (`quotaTwins.ts`); these words are the owner's durable statements on top of
// that. A word is display only: it changes no quota group, route, advice or notice, and nothing is sent to a machine.
//
// The value, format 1 (JSON, words in key order so the same words give the same bytes on every device):
//   { "agora-accounts": 1, "words": { "<key>": { "tool", "machines": [...], "state": "one"|"apart"|"none", "at" } } }
// `none` is a mark that a word was taken back at `at`, so the other devices drop it too instead of bringing it back.
import { tabList } from './tabList';
import { useMemo, useSyncExternalStore } from 'react';
import { type AccountWord, wordKey } from './quotaTwins';
import { type Raw, isObject, mergeByTime } from './settingsSync';

export const FORMAT_KEY = 'agora-accounts';
export const FORMAT = 1;
const KEY = 'agora.accounts.v1';
/** The most words kept; the oldest go first. */
export const MAX_WORDS = 200;
/** The most machines one word names. */
export const MAX_MACHINES = 32;

export type AccountState = AccountWord['state'] | 'none';
export interface AccountEntry { readonly tool: string; readonly machines: readonly string[]; readonly state: AccountState; readonly at: number }
export type AccountEntries = ReadonlyMap<string, AccountEntry>;

const shortId = (s: unknown): s is string => typeof s === 'string' && s.length > 0 && s.length <= 128;

export function trimAccounts(m: Map<string, AccountEntry>): Map<string, AccountEntry> {
  if (m.size <= MAX_WORDS) return m;
  return new Map([...m.entries()].sort((a, b) => b[1].at - a[1].at || (a[0] < b[0] ? -1 : 1)).slice(0, MAX_WORDS));
}

/** Checks one entry as read; anything not shaped like a word is left out. */
function entryOf(e: unknown): AccountEntry | undefined {
  if (!isObject(e) || !shortId(e.tool) || !Array.isArray(e.machines)) return undefined;
  if (e.state !== 'one' && e.state !== 'apart' && e.state !== 'none') return undefined;
  const machines = [...new Set(e.machines.filter(shortId))].sort();
  if (machines.length < 2 || machines.length > MAX_MACHINES) return undefined;
  const at = Number(e.at);
  return { tool: e.tool, machines, state: e.state, at: Number.isFinite(at) && at > 0 ? at : 0 };
}

export interface RemoteAccounts { words: Map<string, AccountEntry>; extra?: Raw }
export type ReadAccounts = { ok: true; remote: RemoteAccounts } | { ok: false; newer: true };

/** Reads the hub's value. Empty, or not this format at all, reads as nothing kept yet; a newer format is not read. Never throws. */
export function readAccounts(text: string): ReadAccounts {
  let value: unknown;
  try { value = text ? JSON.parse(text) : undefined; } catch { return { ok: true, remote: { words: new Map() } }; }
  if (!isObject(value)) return { ok: true, remote: { words: new Map() } };
  const format = value[FORMAT_KEY];
  if (typeof format !== 'number' || !Number.isInteger(format) || format < 1) return { ok: true, remote: { words: new Map() } };
  if (format > FORMAT) return { ok: false, newer: true };
  const words = new Map<string, AccountEntry>();
  if (isObject(value.words)) {
    for (const [, raw] of Object.entries(value.words)) {
      const e = entryOf(raw);
      if (e) words.set(wordKey(e), e);
    }
  }
  const extra = Object.keys(value).filter((k) => k !== FORMAT_KEY && k !== 'words').sort();
  const remote: RemoteAccounts = { words: trimAccounts(words) };
  if (extra.length > 0) remote.extra = Object.fromEntries(extra.map((k) => [k, value[k]]));
  return { ok: true, remote };
}

/** The value for the hub: words in key order. */
export function accountsValue(words: AccountEntries, extra?: Raw): Raw {
  const sorted = [...words.entries()].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
  return { [FORMAT_KEY]: FORMAT, words: Object.fromEntries(sorted.map(([k, e]) => [k, { tool: e.tool, machines: e.machines, state: e.state, at: e.at }])), ...extra };
}

export const mergeAccounts = (local: AccountEntries, remote: RemoteAccounts, limit = Number.MAX_SAFE_INTEGER): Map<string, AccountEntry> =>
  mergeByTime(local, { items: remote.words, ...(remote.extra ? { extra: remote.extra } : {}) }, limit, trimAccounts);

/** The words that count: the marks of taken-back words are left out. */
export const wordsOf = (entries: AccountEntries): AccountWord[] =>
  [...entries.values()].filter((e): e is AccountEntry & { state: AccountWord['state'] } => e.state !== 'none').map((e) => ({ tool: e.tool, machines: e.machines, state: e.state, at: e.at }));

/**
 * The words after the owner says `state` about `machines` of `tool` at `now`: the new word replaces the one with the same machines, and
 * a word the other way round that names two of the same machines is taken back (a mark), so "not the same account" undoes "one account"
 * and the other way round. `none` only takes back. Pure.
 */
export function withWord(entries: AccountEntries, tool: string, machines: readonly string[], state: AccountState, now: number): Map<string, AccountEntry> {
  const ids = [...new Set(machines)].sort();
  const next = new Map(entries);
  if (ids.length < 2 || ids.length > MAX_MACHINES) return next;
  const touching = (e: AccountEntry) => e.tool === tool && e.state !== 'none' && e.machines.filter((m) => ids.includes(m)).length >= 2;
  for (const [k, e] of entries) if (touching(e) && e.state !== state) next.set(k, { ...e, state: 'none', at: now });
  const e: AccountEntry = { tool, machines: ids, state, at: now };
  next.delete(wordKey(e));
  next.set(wordKey(e), e);
  return trimAccounts(next);
}

/** The words after the owner takes back every "not the same account" that names `machine`; words about other machines are left as they are. Pure. */
export function withoutApart(entries: AccountEntries, tool: string, machine: string, now: number): Map<string, AccountEntry> {
  const next = new Map(entries);
  for (const [k, e] of entries) if (e.tool === tool && e.state === 'apart' && e.machines.includes(machine)) next.set(k, { ...e, state: 'none', at: now });
  return next;
}

export const accountsTab = tabList(KEY);
let current: AccountEntries | undefined;
let frozen = false;
let extra: Raw | undefined;
let version = 0;
const listeners = new Set<() => void>();
type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
function storage(): Storage | undefined {
  try { return typeof window !== 'undefined' ? window.localStorage : undefined; } catch { return undefined; }
}
function load(kv: Pick<Storage, 'getItem'> | undefined = storage()): AccountEntries {
  if (current) return current;
  const r = readAccounts(accountsTab.read(kv) ?? '');
  frozen = !r.ok;
  extra = r.ok ? r.remote.extra : undefined;
  current = r.ok ? r.remote.words : new Map();
  return current;
}
export function latestAccounts(kv: Pick<Storage, 'getItem'> | undefined = storage()): AccountEntries {
  const held = load(kv);
  const raw = accountsTab.changed(kv);
  if (raw === undefined) return held;
  const r = readAccounts(raw ?? '');
  if (!r.ok) { frozen = true; return held; }
  extra = r.remote.extra;
  current = mergeAccounts(held, r.remote);
  version++;
  for (const l of listeners) l();
  return current;
}

function save(next: Map<string, AccountEntry>, kv: Pick<Storage, 'setItem' | 'removeItem'> | undefined) {
  current = trimAccounts(next);
  version++;
  if (!frozen) accountsTab.write(kv, current.size || extra ? JSON.stringify(accountsValue(current, extra)) : null);
  for (const l of listeners) l();
}

export const accountsSnapshot = (): AccountEntries => load();
export const applyAccounts = (words: ReadonlyMap<string, AccountEntry>, kv: KV | undefined = storage()) => save(new Map(words), kv);
export const subscribeAccounts = (cb: () => void) => { listeners.add(cb); return () => { listeners.delete(cb); }; };

/** The owner says `state` about `machines` of `tool` (the buttons of a folded card). */
export function setAccountWord(tool: string, machines: readonly string[], state: AccountState, kv: KV | undefined = storage(), now = Date.now()) {
  save(withWord(latestAccounts(kv), tool, machines, state, now), kv);
}

/** "Allow merging again" on a machine kept apart: its own "not the same account" words are taken back, no other word. */
export function allowMerging(tool: string, machine: string, kv: KV | undefined = storage(), now = Date.now()) {
  save(withoutApart(latestAccounts(kv), tool, machine, now), kv);
}

/** The owner's words, for a view built from them; changes whenever a word does (a click, a sync). */
export function useAccountWords(): AccountWord[] {
  const v = useSyncExternalStore(subscribeAccounts, () => { load(); return version; }, () => 0);
  return useMemo(() => wordsOf(load()), [v]);
}

// For tests: forget what this visit held.
export const resetAccounts = () => { current = undefined; frozen = false; extra = undefined; version++; };
