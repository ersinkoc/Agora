// t-4140 (shell-chrome.md, the status bar's work in progress): a hand-on this window sent (ADR-0156, **Hand on at checkpoint…**) while
// the hub and the other machine work on it, for the shell's status bar. Nothing reports a hand-on until it is answered, so the window
// that sent it keeps it here until the answer (moved, refused or failed), or until it is too old to still be going. Plain data and a tiny
// store; nothing here is sent anywhere.
import { useSyncExternalStore } from 'react';

export interface HandOnWork {
  /** The hand-on's own id (its transfer id), so a retry of the same request is one entry. */
  readonly key: string;
  /** The task's title and the target's machine, as the window names them. */
  readonly task: string;
  readonly machine: string;
  /** The task's project: a click opens its Board. */
  readonly projectId: string;
  readonly startedMs: number;
}

/** A hand-on older than this is no longer shown: its answer was lost (the request itself gives up well before). */
export const HANDON_MAX_MS = 5 * 60_000;

let items: readonly HandOnWork[] = [];
const listeners = new Set<() => void>();
const emit = () => { for (const l of listeners) l(); };

export function startHandOn(h: HandOnWork): void {
  items = [...items.filter((x) => x.key !== h.key), h];
  emit();
}

export function endHandOn(key: string): void {
  const next = items.filter((x) => x.key !== key);
  if (next.length !== items.length) { items = next; emit(); }
}

/** The hand-ons still going at `now`, oldest first. */
export const handOnsAt = (all: readonly HandOnWork[], now: number): HandOnWork[] => all.filter((h) => now - h.startedMs < HANDON_MAX_MS);

export function useHandOns(): readonly HandOnWork[] {
  return useSyncExternalStore((l) => { listeners.add(l); return () => { listeners.delete(l); }; }, () => items, () => items);
}

/** Tests only. */
export const handOnsNow = (): readonly HandOnWork[] => items;
/** Forgets them all: a new connection (another person or hub, F518906), and tests. */
export function resetHandOns(): void { items = []; emit(); }
