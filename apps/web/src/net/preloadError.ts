// t-5385: a lazy part of the window (a terminal, a dialog) loads its styles through Vite's preload, which throws "Unable to preload
// CSS for <url>" when the browser drops that stylesheet. While the page is going away (a reload, a sign-out to another address, a
// closed tab) WebKit fails every stylesheet still loading, and the throw landed as an uncaught error on a page that was already
// leaving (CI 48330649244, e2e-live-controls under WebKit). Vite lets the page take the error (`vite:preloadError`, cancelable): it is
// taken then, and only then. Any other failure (a hub updated under an open window, so the part's file is gone) throws as before.

/** Hears `vite:preloadError` on `host` and takes it quietly while the page is leaving. */
export function installPreloadErrorHandler(host: Pick<Window, 'addEventListener'> = window): void {
  let leaving = false;
  host.addEventListener('pagehide', () => { leaving = true; });
  host.addEventListener('beforeunload', () => { leaving = true; });
  // A page kept in the back-forward cache comes back alive.
  host.addEventListener('pageshow', () => { leaving = false; });
  host.addEventListener('vite:preloadError', (e) => {
    if (leaving) e.preventDefault();
  });
}
