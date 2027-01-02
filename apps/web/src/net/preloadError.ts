// t-5385: a lazy part of the window (a terminal, a dialog) loads its styles through Vite's preload, which throws "Unable to preload
// CSS for <url>" when the browser drops that stylesheet. While the page is going away (a reload, a sign-out to another address, a
// closed tab) WebKit fails every stylesheet still loading, and the throw landed as an uncaught error on a page that was already
// leaving (CI 48330649244, e2e-live-controls under WebKit). Vite lets the page take the error (`vite:preloadError`, cancelable).
//
// t-5444: after a hub update, an old window can ask for a stylesheet or script whose file name the hub no longer has. A confirmed
// replacement bootstrap marks the window once, offering the existing manual Reload with its draft guard. An offline request or the
// same bootstrap does not prove an update (t-17036). This shared notice also covers button imports outside `lazyPart`.
//
// A stylesheet's error is taken: Vite goes on to load the script, so the part can still draw, and the stylesheet is asked for again
// (net/lateStyles.ts, t-19508), also while the page seems to be leaving (a mailto: link, a download: it stays) and for a fetch ahead of
// use. Left alone there, the error would stop the helper at the first refused stylesheet and keep quiet about the others. A script's
// error is left to reject into its loader. Taking it makes Vite resolve its import to nothing (`baseModule().catch(handlePreloadError)`)
// and a later module-property read would fail. Only a departing document takes every error (t-5385); Jobs validates an empty result and
// catches its prefetch rejection (t-17038). A window-wide update hint never replaces an already loaded part.

import { askStylesAgain, forgetLostStyles, styleLost } from './lateStyles';
import { capturePartFiles, verifyPartFiles } from './partFiles';

type Listener = () => void;
let updated = false;
let leaving = false;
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
/** Fetches a part ahead of its use. While it goes on, a file that does not come says nothing, and a script's error is not taken: the network
 *  may only be away for a moment, and nobody has asked for the part yet. A part that is drawn says it itself (`lazyPart`). */
export async function quietly<T>(load: () => Promise<T>): Promise<T> {
  quiet += 1;
  try { return await load(); } finally { quiet -= 1; }
}

/** The address in Vite's words for a stylesheet it could not load (its preload helper's `Unable to preload CSS for <url>`). */
function stylesheet(payload: unknown): string | undefined {
  return payload instanceof Error ? /^Unable to preload CSS for (\S+)$/.exec(payload.message)?.[1] : undefined;
}

export const pageLeaving = () => leaving;
/** A person can cancel beforeunload. Their explicit Retry confirms this document is still in use. */
export const pageRemains = () => { leaving = false; };

/** Take departing-document errors quietly. Otherwise leave script failures with their loader, take a stylesheet failure, and keep the
 *  existing window notice only when the server positively names a replacement build. A refused stylesheet is asked for again in each case. */
export function installPreloadErrorHandler(host: Pick<Window, 'addEventListener'> = window): void {
  leaving = false;
  forgetLostStyles();
  if (typeof document !== 'undefined') capturePartFiles();
  host.addEventListener('pagehide', () => { leaving = true; });
  host.addEventListener('beforeunload', () => { leaving = true; });
  // A page kept in the back-forward cache comes back alive.
  host.addEventListener('pageshow', (e) => { leaving = false; if (e.persisted) askStylesAgain(); });
  host.addEventListener('online', askStylesAgain);
  host.addEventListener('vite:preloadError', (e) => {
    const style = stylesheet((e as Event & { payload?: unknown }).payload);
    if (style) styleLost(style, leaving);
    if (style || leaving) e.preventDefault();
    if (leaving || quiet > 0) return;
    void verifyPartFiles().then(result => {
      if (!leaving && result === 'updated') appUpdated.mark();
    });
  });
}
