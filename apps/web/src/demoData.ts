// t-10828 (the web budget): the demo data (`fixtures.ts`) is a chunk of its own, off the first load of a window with a session, which
// never shows it. A window without one (the demo page, the gallery, the development page) loads it before its first paint
// (`windowMain.prepareWindow`); a window whose session ended (a refused token, Lock) loads it when it is asked for, and draws again.
import { useEffect, useSyncExternalStore } from 'react';

export type DemoFixtures = typeof import('./fixtures');

/** The gallery's "now": a constant, so its pictures never change with the clock. Here, not in `fixtures.ts`, as the gallery's
 *  module-level samples read it before the demo data is loaded. */
export const GALLERY_NOW = 1_700_000_000_000;

let loaded: DemoFixtures | undefined;
let loading: Promise<DemoFixtures> | undefined;
const listeners = new Set<() => void>();

/** Whether a window's first paint waits for the demo data: one without a session (the demo page, the development page) and the gallery. */
export const demoFirst = (session: boolean, hash: string): boolean => !session || hash.startsWith('#/gallery');

/** Loads the demo data, once; a load that failed is tried again at the next call. */
export function loadDemo(): Promise<DemoFixtures> {
  return (loading ??= import('./fixtures').then((m) => {
    loaded = m;
    for (const listener of listeners) listener();
    return m;
  }, (error: unknown) => {
    loading = undefined;
    throw error;
  }));
}

/** The demo data when it is loaded. */
export const demoData = (): DemoFixtures | undefined => loaded;

/** The demo data, for a part drawn only once it is loaded (the gallery's samples under `Gallery`'s gate, the development page). */
export function loadedDemo(): DemoFixtures {
  if (!loaded) throw new Error('the demo data is not loaded');
  return loaded;
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
};

/** The demo data, drawn again once it is loaded; `want` loads it. */
export function useDemo(want: boolean): DemoFixtures | undefined {
  const demo = useSyncExternalStore(subscribe, demoData, demoData);
  useEffect(() => {
    if (want && !demo) loadDemo().catch((error: unknown) => console.error('could not load the demo data', error));
  }, [want, demo]);
  return demo;
}
