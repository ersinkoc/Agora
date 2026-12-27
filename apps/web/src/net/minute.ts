import { useSyncExternalStore } from 'react';

// One clock for every line that says how long something still takes: it goes round once a minute, and only while such a line is on screen.
const MINUTE_MS = 60_000;
const listeners = new Set<() => void>();
let timer: ReturnType<typeof setInterval> | undefined;
let minutes = 0;

function subscribe(changed: () => void): () => void {
  listeners.add(changed);
  timer ??= setInterval(() => { minutes += 1; for (const l of listeners) l(); }, MINUTE_MS);
  return () => {
    listeners.delete(changed);
    if (listeners.size === 0) { clearInterval(timer); timer = undefined; }
  };
}
const still = () => () => {};

/** Draws its component again every minute while `on`. */
export function useMinute(on: boolean): void {
  useSyncExternalStore(on ? subscribe : still, () => minutes, () => minutes);
}
