// The idle lock (ADR-0067): when the owner turned it on for this browser (This device), the window locks itself after that many
// minutes without a key press, a click, a touch or a scroll. Off by default. The choice is kept in this browser only; locking
// never touches agents, it only hides the window until the screen password is typed again.

import { useSyncExternalStore } from 'react';

export const IDLE_CHOICES = [0, 5, 10, 30, 60] as const;
export type IdleMinutes = (typeof IDLE_CHOICES)[number];

const KEY = 'agora.idleLock';

type Store = Pick<Storage, 'getItem' | 'setItem'>;

function local(): Store | undefined {
  try { return window.localStorage; } catch { return undefined; }
}

export function idleMinutes(store: Store | undefined = local()): IdleMinutes {
  let raw: string | null = null;
  try { raw = store?.getItem(KEY) ?? null; } catch { /* unavailable */ }
  const n = Number(raw);
  return (IDLE_CHOICES as readonly number[]).includes(n) ? (n as IdleMinutes) : 0;
}

export function setIdleMinutes(minutes: IdleMinutes, store: Store | undefined = local()): void {
  try { store?.setItem(KEY, String(minutes)); } catch { /* private mode: lasts until reload */ }
  // Only this browser's own choice reaches the running windows (a test's own store is not this browser's).
  if (store === local()) { held = minutes; for (const l of listeners) l(); }
}

// t-13635: the running window follows a change made anywhere in this browser: Settings, a settings file applied here (both through
// `setIdleMinutes`), or another window (its storage event). The watch starts its count again at the change, so a shorter time never
// locks at once for idle time before it, and locking is never undone by a change: a locked window stays locked.
let held: IdleMinutes | undefined;
const listeners = new Set<() => void>();
const fromStorage = (e: StorageEvent) => {
  if (e.key !== KEY && e.key !== null) return;
  held = idleMinutes();
  for (const l of listeners) l();
};
function subscribeIdle(l: () => void): () => void {
  if (listeners.size === 0 && typeof window !== 'undefined') window.addEventListener('storage', fromStorage);
  listeners.add(l);
  return () => {
    listeners.delete(l);
    if (listeners.size === 0 && typeof window !== 'undefined') window.removeEventListener('storage', fromStorage);
  };
}
const currentIdle = (): IdleMinutes => (held ??= idleMinutes());

/** This browser's idle lock, kept up to date (see above). */
export const useIdleMinutes = (): IdleMinutes => useSyncExternalStore(subscribeIdle, currentIdle, currentIdle);

// What the person does that counts as "still here".
export const ACTIVITY = ['keydown', 'pointerdown', 'pointermove', 'wheel', 'touchstart', 'scroll'] as const;

// Calls `onIdle` once after `minutes` without activity on `target`; any activity starts the count again. Returns the stop function.
// `minutes` 0 watches nothing.
export function watchIdle(minutes: number, onIdle: () => void, target: Pick<EventTarget, 'addEventListener' | 'removeEventListener'>): () => void {
  if (minutes <= 0) return () => {};
  const ms = minutes * 60_000;
  let timer: ReturnType<typeof setTimeout> | undefined;
  // Set by stop: an event already being delivered (or a listener the target keeps) then changes nothing.
  let stopped = false;
  // Idle time is measured on both clocks and the larger one wins: `performance.now()` is steady but on some systems stops while
  // the computer sleeps, `Date.now()` counts the sleep. A person coming back after a sleep longer than the limit finds the window
  // locked at their first touch, instead of that touch starting the count again.
  let last = performance.now();
  let lastWall = Date.now();
  const idleFor = () => Math.max(performance.now() - last, Date.now() - lastWall);
  const lock = () => {
    if (stopped) return;
    stop();
    onIdle();
  };
  // Record every event without restarting the timer on every pointer move.
  const active = () => {
    if (stopped) return;
    if (idleFor() >= ms) {
      lock();
      return;
    }
    last = performance.now();
    lastWall = Date.now();
  };
  const fire = () => {
    timer = undefined;
    const remaining = ms - idleFor();
    if (remaining > 0) {
      timer = setTimeout(fire, Math.ceil(remaining));
      return;
    }
    lock();
  };
  const stop = () => {
    stopped = true;
    if (timer !== undefined) clearTimeout(timer);
    timer = undefined;
    for (const e of ACTIVITY) target.removeEventListener(e, active, { capture: true });
  };
  for (const e of ACTIVITY) target.addEventListener(e, active, { capture: true, passive: true });
  timer = setTimeout(fire, ms);
  return stop;
}
