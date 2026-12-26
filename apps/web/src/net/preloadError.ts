// t-5385: a lazy part of the window (a terminal, a dialog) loads its styles through Vite's preload, which throws "Unable to preload
// CSS for <url>" when the browser drops that stylesheet. While the page is going away (a reload, a sign-out to another address, a
// closed tab) WebKit fails every stylesheet still loading, and the throw landed as an uncaught error on a page that was already
// leaving (CI 48330649244, e2e-live-controls under WebKit). Vite lets the page take the error (`vite:preloadError`, cancelable).
//
// t-5444: the other failure is a window left open while its hub was updated: the part's file names changed with the update, so its
// stylesheet or script is a 404. That error is taken too, and the window says so once ("Agora was updated. Reload to continue.",
// components/UpdatedNotice.tsx). It never reloads by itself: an unsent draft must survive. Only a stylesheet's error is taken then:
// Vite goes on to load the part's script, and the part draws without its styles. A script's error is left to throw, because a taken
// one makes Vite's import resolve to nothing (its helper ends in `baseModule().catch(handlePreloadError)`) and the part would fail
// later on an empty module; thrown, it reaches the part's own boundary, which draws the same words in its place (`lazyPart`,
// `PartBoundary`).

type Listener = () => void;
let updated = false;
const listeners = new Set<Listener>();

/** Whether this window has found a part of itself missing since it was opened: the hub it came from was updated. */
export const appUpdated = {
  get: (): boolean => updated,
  subscribe(listener: Listener): () => void {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  },
  /** Once: a second missing part says nothing new. */
  mark(): void {
    if (updated) return;
    updated = true;
    for (const l of [...listeners]) l();
  },
  /** For tests. */
  reset(): void { updated = false; },
};

let quiet = 0;
/** Fetches a part ahead of its use. While it goes on, a file that does not come says nothing and is not taken: the network may only be
 *  away for a moment, and nobody has asked for the part yet. A part that is drawn says it itself (`lazyPart`). */
export async function quietly<T>(load: () => Promise<T>): Promise<T> {
  quiet += 1;
  try { return await load(); } finally { quiet -= 1; }
}

/** Vite's words for a stylesheet it could not load (its preload helper's `Unable to preload CSS for <url>`). */
function stylesheet(payload: unknown): boolean {
  return payload instanceof Error && payload.message.startsWith('Unable to preload CSS');
}

/** Hears `vite:preloadError` on `host`: taken quietly while the page is leaving; while it stays, said (`appUpdated`), and taken only
 *  for a stylesheet. */
export function installPreloadErrorHandler(host: Pick<Window, 'addEventListener'> = window): void {
  let leaving = false;
  host.addEventListener('pagehide', () => { leaving = true; });
  host.addEventListener('beforeunload', () => { leaving = true; });
  // A page kept in the back-forward cache comes back alive.
  host.addEventListener('pageshow', () => { leaving = false; });
  host.addEventListener('vite:preloadError', (e) => {
    if (leaving) { e.preventDefault(); return; }
    if (quiet > 0) return;
    appUpdated.mark();
    if (stylesheet((e as Event & { payload?: unknown }).payload)) e.preventDefault();
  });
}
