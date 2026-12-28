// How agents are pictured in the window (t-16284): Logo (default), Character (SVG silhouette mask in the agent's accent colour),
// or Emoji. Stored locally under AGENT_LOOK_KEY (no protocol or schema change). The character catalog (`../characters/load`) is
// loaded lazily only when the person chooses Character or Emoji, so the default Logo path adds zero character data to startup.
import { useSyncExternalStore } from 'react';

export type AgentLook = 'logo' | 'character' | 'emoji';
export const AGENT_LOOK_VALUES: readonly AgentLook[] = ['logo', 'character', 'emoji'];
export const AGENT_LOOK_KEY = 'agora.agent.look.v1';

export interface CharacterEntry {
  readonly id: string;
  readonly emoji: string;
  readonly svg: string;
}

export type CharacterLookup = (kind?: string | null) => Readonly<CharacterEntry>;

const listeners = new Set<() => void>();
let memoryLook: AgentLook = 'logo';
let loaded: CharacterLookup | undefined;
let loading: Promise<void> | undefined;
const defaultLoader = () => import('../characters/load').then((m) => m.loadCharacters());
let loader: () => Promise<{ characterForKind: CharacterLookup }> = defaultLoader;

const isLook = (v: unknown): v is AgentLook => v === 'logo' || v === 'character' || v === 'emoji';

function readStored(): AgentLook {
  try {
    const raw = globalThis.localStorage?.getItem(AGENT_LOOK_KEY);
    return isLook(raw) ? raw : 'logo';
  } catch {
    return memoryLook;
  }
}

let current: AgentLook = readStored();

function notify() {
  for (const fn of listeners) fn();
}

function ensureCatalog() {
  if (loaded || loading) return;
  loading = loader()
    .then((mod) => {
      loaded = mod.characterForKind;
      notify();
    })
    .catch(() => {
      // Allow a later retry if a chunk fetch failed transiently; stay on the logo fallback meanwhile.
      loading = undefined;
    });
}

if (current !== 'logo') ensureCatalog();

export function getAgentLook(): AgentLook {
  return current;
}

export function setAgentLook(next: AgentLook): void {
  const safe: AgentLook = isLook(next) ? next : 'logo';
  if (safe === current && memoryLook === safe) {
    if (safe !== 'logo') ensureCatalog();
    return;
  }
  current = safe;
  memoryLook = safe;
  try {
    if (safe === 'logo') globalThis.localStorage?.removeItem(AGENT_LOOK_KEY);
    else globalThis.localStorage?.setItem(AGENT_LOOK_KEY, safe);
  } catch {
    // Keep the choice in memory for this visit when storage is unavailable.
  }
  if (safe !== 'logo') ensureCatalog();
  notify();
}

export function reloadAgentLook(): void {
  current = readStored();
  if (current !== 'logo') ensureCatalog();
  notify();
}

export function subscribeAgentLook(cb: () => void): () => void {
  listeners.add(cb);
  return () => { listeners.delete(cb); };
}

export function getCharacterLookup(): CharacterLookup | undefined {
  return current === 'logo' ? undefined : loaded;
}

/** Current look setting ('logo' | 'character' | 'emoji'). */
export function useAgentLook(): AgentLook {
  return useSyncExternalStore(subscribeAgentLook, getAgentLook, () => 'logo');
}

/** Loaded `characterForKind` function once the person picks Character or Emoji; `undefined` on Logo or while loading. */
export function useCharacterLookup(): CharacterLookup | undefined {
  return useSyncExternalStore(subscribeAgentLook, getCharacterLookup, () => undefined);
}

/** Test helper: swap or clear the loaded lookup without relying on dynamic import timing. */
export function setCharacterLookupForTest(fn: CharacterLookup | undefined): void {
  loaded = fn;
  loading = fn ? Promise.resolve() : undefined;
  notify();
}

/** Test helper: override the lazy catalog loader to test failed loads and retries. */
export function setCharacterLoaderForTest(fn: (() => Promise<{ characterForKind: CharacterLookup }>) | undefined): void {
  loader = fn ?? defaultLoader;
  loaded = undefined;
  loading = undefined;
  notify();
}

if (typeof window !== 'undefined') {
  window.addEventListener?.('storage', (e) => {
    if (e.key === AGENT_LOOK_KEY || e.key === null) reloadAgentLook();
  });
}
