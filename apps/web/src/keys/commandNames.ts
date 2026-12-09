import { useSyncExternalStore } from 'react';

// Command identifiers are an optional aid for people editing keybinding files.
const KEY = 'ui.keys.showCommandNames';
const CHANGE = 'keys-command-names-changed';
let visit: boolean | undefined;

function shown(): boolean {
  if (visit !== undefined) return visit;
  try { return localStorage.getItem(KEY) === 'true'; } catch { return false; }
}

function subscribe(update: () => void): () => void {
  const storage = (event: StorageEvent) => { if (event.key === KEY || event.key === null) update(); };
  window.addEventListener(CHANGE, update);
  window.addEventListener('storage', storage);
  return () => {
    window.removeEventListener(CHANGE, update);
    window.removeEventListener('storage', storage);
  };
}

export function useShowCommandNames(): boolean {
  return useSyncExternalStore(subscribe, shown, () => false);
}

export function setShowCommandNames(value: boolean): void {
  try {
    if (value) localStorage.setItem(KEY, 'true');
    else localStorage.removeItem(KEY);
    visit = undefined;
  } catch { visit = value; }
  window.dispatchEvent(new Event(CHANGE));
}
