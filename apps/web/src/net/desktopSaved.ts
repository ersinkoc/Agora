// t-13191: a file the window saves inside the desktop app. A browser shows a download itself; the app's webview on macOS and Linux saves it
// or fails without a word, so the shell calls `window.__agoraSaved` at the end of each and the window's notice says it
// (components/SavedNotice.tsx). On Windows the webview shows its own list and the shell calls nothing.
import { inDesktopApp } from './desktopShell';

export interface Saved { name: string; folder: string; ok: boolean }
type Listener = () => void;
let last: Saved | undefined;
const listeners = new Set<Listener>();
const tell = () => { for (const listener of listeners) listener(); };

/** One at a time: a newer end replaces the one shown. */
export const savedFile = {
  get: (): Saved | undefined => last,
  subscribe: (listener: Listener): (() => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; },
  show: (saved: Saved): void => { last = saved; tell(); },
  close: (): void => { if (last === undefined) return; last = undefined; tell(); },
};

export function readSaved(raw: unknown): Saved | undefined {
  if (!raw || typeof raw !== 'object') return undefined;
  const { name, folder, ok } = raw as Record<string, unknown>;
  return typeof name === 'string' && name !== '' && typeof folder === 'string' && typeof ok === 'boolean' ? { name, folder, ok } : undefined;
}

interface SavedWindow { __agoraSaved?: (raw: unknown) => void }

export function installDesktopSaved(w: (Window & SavedWindow) | undefined = typeof window !== 'undefined' ? window : undefined): void {
  if (!w || !inDesktopApp(w)) return;
  w.__agoraSaved = (raw) => { const saved = readSaved(raw); if (saved) savedFile.show(saved); };
}
