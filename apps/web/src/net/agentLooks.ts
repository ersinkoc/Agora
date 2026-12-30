// Personal appearance: a browser cache backed by this person's opaque agent_looks value (ADR-0140 Amendment A).
// Only closed choice IDs are applied. Unknown safe IDs are retained for a newer window; newer cache formats are not overwritten.
import { useSyncExternalStore } from 'react';
import { isAgentChoice, type AgentChoice } from '../characters/choiceIds';
import { tabList } from './tabList';

export const AGENT_LOOKS_KEY = 'agora.agentLooks.v1';
export const MAX_AGENT_LOOKS = 500;
export const MAX_AGENT_LOOK_BYTES = 256 * 1024;
export type LookIssue = 'newer' | 'too-large' | 'unavailable';
type KV = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
export interface LookEntry { id: string; at: number; [key: string]: unknown }
interface Cache { looks: Map<string, LookEntry>; extra: Record<string, unknown>; issue?: LookIssue }
const object = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const safeId = (id: unknown): id is string => typeof id === 'string' && (id === '' || /^(character|emoji):[a-z][a-z0-9-]{0,40}$/.test(id));
export const trimAgentLooks = (items: Map<string, LookEntry>) => items.size <= MAX_AGENT_LOOKS ? items
  : new Map([...items].sort((a, b) => b[1].at - a[1].at || (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0)).slice(0, MAX_AGENT_LOOKS));
const trim = trimAgentLooks;

export function readAgentLooks(raw: unknown): Cache {
  const empty: Cache = { looks: new Map(), extra: {} };
  if (typeof raw !== 'string') return empty;
  if (raw.length > MAX_AGENT_LOOK_BYTES || new TextEncoder().encode(raw).length > MAX_AGENT_LOOK_BYTES) return { ...empty, issue: 'too-large' };
  let value: unknown;
  try { value = JSON.parse(raw); } catch { return empty; }
  if (!object(value)) return empty;
  if (typeof value.v === 'number' && value.v > 1) return { ...empty, issue: 'newer' };
  if (value.v !== 1 || !object(value.looks)) return empty;
  const looks = new Map<string, LookEntry>();
  for (const [agent, item] of Object.entries(value.looks)) {
    if (!agent || agent.length > 321 || !object(item) || !safeId(item.id) || typeof item.at !== 'number' || !Number.isSafeInteger(item.at) || item.at < 0) continue;
    looks.set(agent, { ...item, id: item.id, at: item.at });
  }
  const { v: _v, looks: _looks, ...extra } = value;
  return { looks: trim(looks), extra };
}

export const agentLooksTab = tabList(AGENT_LOOKS_KEY);
const tab = agentLooksTab;
let current: Cache | undefined;
let writeIssue: LookIssue | undefined;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach(fn => fn());
const subscribe = (fn: () => void) => { listeners.add(fn); return () => { listeners.delete(fn); }; };
const noSubscribe = () => () => {};
function storage(): Storage | undefined { try { return typeof window === 'undefined' ? undefined : window.localStorage; } catch { return undefined; } }
function load(kv?: KV): Cache { return current ??= readAgentLooks(tab.read(kv ?? storage())); }
function latest(kv: KV | undefined): Cache {
  const held = load(kv), raw = tab.changed(kv);
  if (raw === undefined) return held;
  const next = readAgentLooks(raw);
  if (raw !== null && !next.issue && !held.issue) {
    for (const [id, entry] of held.looks) if (entry.at > (next.looks.get(id)?.at ?? -1)) next.looks.set(id, entry);
    next.looks = trim(next.looks);
  }
  current = next; emit(); return next;
}

export function agentChoiceOf(agent: string): AgentChoice | undefined {
  const id = load().looks.get(agent)?.id;
  return isAgentChoice(id) ? id : undefined;
}
export const agentLooksAreNewer = () => load().issue === 'newer';
const readIssue = () => load().issue;
/** An open editor notices another tab protecting or unprotecting the cache, even when every applied choice is undefined. */
export const useAgentLooksIssue = () => useSyncExternalStore(subscribe, readIssue, () => undefined);
export const agentLooksWriteIssue = () => writeIssue;
/** An empty ID inherits the general look and keeps a timestamped removal mark. */
export function setAgentChoice(agent: string, id: AgentChoice | '', kv: KV | undefined = storage(), at = Date.now()): boolean {
  writeIssue = undefined;
  if (!agent || agent.length > 321 || (id !== '' && !isAgentChoice(id)) || !Number.isSafeInteger(at) || at < 0) { writeIssue = 'unavailable'; return false; }
  const held = latest(kv);
  if (held.issue) { writeIssue = held.issue; return false; }
  const looks = new Map(held.looks); looks.set(agent, { id, at });
  const next = trim(looks);
  if (!next.has(agent)) { writeIssue = 'unavailable'; return false; }
  let text: string;
  try { text = JSON.stringify({ ...held.extra, v: 1, looks: Object.fromEntries(next) }); }
  catch { writeIssue = 'unavailable'; return false; }
  if (new TextEncoder().encode(text).length > MAX_AGENT_LOOK_BYTES) { writeIssue = 'too-large'; return false; }
  current = { ...held, looks: next };
  tab.write(kv, text);
  emit(); return true;
}
export function forgetAgentLook(agent: string): void { if (load().looks.get(agent)?.id) setAgentChoice(agent, ''); }
export function useAgentChoice(agent?: string): AgentChoice | undefined {
  return useSyncExternalStore(agent ? subscribe : noSubscribe, () => agent ? agentChoiceOf(agent) : undefined, () => undefined);
}
export const agentLooksSnapshot = () => load().looks as ReadonlyMap<string, LookEntry>;
/** Sync reads check another tab's bytes, while ordinary avatar renders keep their primitive cached snapshot. */
export const latestAgentLooks = (kv: KV | undefined = storage()) => latest(kv).looks as ReadonlyMap<string, LookEntry>;
export const agentLooksReadIssue = readIssue;
export const subscribeAgentLooks = subscribe;
/** Applies a settled list; a different person's tag replaces local metadata as well as entries. */
export function applyAgentLooks(items: ReadonlyMap<string, LookEntry>, kv: KV | undefined = storage(), replacePerson = false): boolean {
  const held: Cache = replacePerson ? { looks: new Map(), extra: {} } : latest(kv);
  if (held.issue) { writeIssue = held.issue; return false; }
  let text: string;
  try { text = JSON.stringify({ ...held.extra, v: 1, looks: Object.fromEntries(items) }); }
  catch { writeIssue = 'unavailable'; return false; }
  const next = readAgentLooks(text);
  if (next.issue) { writeIssue = next.issue; return false; }
  current = next; writeIssue = undefined; tab.write(kv, text); emit(); return true;
}
/** Test reset; ordinary readers keep a stable primitive snapshot and do not read storage on every render. */
export function resetAgentLooks(): void { current = undefined; writeIssue = undefined; emit(); }
if (typeof window !== 'undefined') window.addEventListener('storage', event => { if (event.key === AGENT_LOOKS_KEY || event.key === null) latest(storage()); });
