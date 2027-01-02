import { askStylesAgain } from './lateStyles';
import { appUpdated } from './preloadError';

/** The production bundle the window loaded, alongside the hub's public web assets. */
export function bundleEntry(doc: Document): string | undefined {
  for (const script of doc.querySelectorAll<HTMLScriptElement>('script[type="module"][src]')) {
    const url = new URL(script.src, doc.URL);
    if (url.origin === doc.location.origin && /^\/assets\/index-[\w-]+\.js$/.test(url.pathname)) return url.pathname;
  }
}

/** Check once after each return. Ignore a response from a connection that has since dropped. */
export function watchBundle(entry: string | undefined, fetcher: typeof fetch = fetch) {
  let wasLive = false;
  let live = false;
  let pending: AbortController | undefined;
  const cancel = () => {
    pending?.abort();
    pending = undefined;
  };
  return {
    link(isLive: boolean) {
      if (live === isLive) return;
      live = isLive;
      if (!live) { cancel(); return; }
      const reconnect = wasLive;
      wasLive = true;
      if (!reconnect) return;
      // A stylesheet lost while the hub was away (t-19508).
      askStylesAgain();
      if (!entry) return;
      const probe = new AbortController();
      pending = probe;
      void fetcher(entry, { method: 'HEAD', cache: 'no-store', credentials: 'omit', redirect: 'error', signal: probe.signal })
        .then((response) => {
          if (!probe.signal.aborted && response.status === 404) appUpdated.mark();
        }, () => { /* An unreachable hub cannot establish that the bundle changed. */ })
        .finally(() => { if (pending === probe) pending = undefined; });
    },
    close: cancel,
  };
}
