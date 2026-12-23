// t-3845 (the settings-regroup audit, section 4, point 3): agent installs the person started from this window that are still going,
// for the shell's status bar. A machine reports its own update's stage (`MachineModel.update`), but nothing reports an install until it
// is finished: so the window that started one keeps it here until the machine's finished event for it, or until it is too old to still
// be going. Plain data and a tiny store; nothing here is sent anywhere.
import { useSyncExternalStore } from 'react';

export interface Install {
  /** The machine and the install id it gave (`agentInstallStarted.installId`). */
  readonly node: string;
  readonly installId: string;
  /** The agent's display name, as its plan named it. */
  readonly name: string;
  readonly startedMs: number;
}

/** An install older than this is no longer shown: the machine went away, or its finished event was lost. */
export const INSTALL_MAX_MS = 30 * 60_000;

let items: readonly Install[] = [];
const listeners = new Set<() => void>();
const emit = () => { for (const l of listeners) l(); };
const same = (a: { node: string; installId: string }, b: { node: string; installId: string }) => a.node === b.node && a.installId === b.installId;

export function startInstall(i: Install): void {
  items = [...items.filter((x) => !same(x, i)), i];
  emit();
}

/** Drops the installs the machines say are finished. */
export function settleInstalls(finished: readonly { node: string; installId: string }[]): void {
  const next = items.filter((i) => !finished.some((f) => same(f, i)));
  if (next.length !== items.length) { items = next; emit(); }
}

/** The installs still going at `now`, oldest first. */
export const installsAt = (all: readonly Install[], now: number): Install[] => all.filter((i) => now - i.startedMs < INSTALL_MAX_MS);

/** What is held now (F518909's test reads it without React). */
export const installsNow = (): readonly Install[] => items;

export function useInstalls(): readonly Install[] {
  return useSyncExternalStore((l) => { listeners.add(l); return () => { listeners.delete(l); }; }, () => items, () => items);
}

/** Forgets them all: a new connection (another person or hub, F518906), and tests. */
export function resetInstalls(): void { items = []; emit(); }
