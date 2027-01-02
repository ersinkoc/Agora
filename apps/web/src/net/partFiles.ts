import { LIMIT_MS } from './reloadPage';

type Bootstrap = { scripts: string[]; application: string[] };
/** What the hub said of the window's build: another one, this one, or no answer that says it. */
export type PartFiles = 'updated' | 'same' | 'unreachable';
let bootstrap: Bootstrap | undefined;
let checking: Promise<PartFiles> | undefined;
let bootstrapAddress: string | undefined;
const MAX_HTML_BYTES = 512 * 1024;

function identity(page: Pick<Document, 'querySelectorAll' | 'querySelector'>, address: string): Bootstrap | undefined {
  const at = new URL(address);
  const urls = (selector: string, attribute: string) => [...page.querySelectorAll(selector)].flatMap(element => {
    try {
      const raw = element.getAttribute(attribute)?.trim(); if (!raw) return [];
      const url = new URL(raw, at);
      return url.origin === at.origin && url.pathname.startsWith('/assets/') && !url.search && !url.hash ? [url.href] : [];
    } catch { return []; }
  }).sort();
  let manifest = false, icon = false;
  const application = [...page.querySelectorAll('link[rel="manifest"], link[rel="icon"], link[rel="apple-touch-icon"]')].flatMap(element => {
    try {
      const raw = element.getAttribute('href')?.trim(); if (!raw) return [];
      const url = new URL(raw, at), rel = element.getAttribute('rel')!.toLowerCase();
      if (url.origin !== at.origin || url.protocol !== at.protocol || url.search || url.hash) return [];
      if (rel === 'manifest') manifest = true; else icon = true;
      return [JSON.stringify([rel, url.href, element.getAttribute('sizes'), element.getAttribute('type')])];
    } catch { return []; }
  }).sort();
  const scripts = urls('script[type="module"][src]', 'src');
  return scripts.length && manifest && icon && page.querySelector('#root') ? { scripts, application } : undefined;
}

/** Record the bootstrap module names and application links; preloaded styles do not name a different build. */
export function capturePartFiles(page: Document = document): void {
  const address = new URL(page.location.href); address.search = ''; address.hash = '';
  bootstrapAddress = address.href;
  bootstrap = identity(page, bootstrapAddress);
}

/** A failed load is not proof of an update. Ask only this page, with no token query, redirects or unbounded body. */
export function verifyPartFiles(): Promise<PartFiles> {
  if (!bootstrap || !bootstrapAddress || typeof document === 'undefined') return Promise.resolve('unreachable');
  return checking ??= (async (): Promise<PartFiles> => {
    const controller = new AbortController(), limit = setTimeout(() => controller.abort(), LIMIT_MS);
    try {
      const address = bootstrapAddress!;
      const response = await fetch(address, { cache: 'no-store', credentials: 'same-origin', redirect: 'error', referrerPolicy: 'no-referrer', signal: controller.signal });
      if (!response.ok || response.redirected || !response.headers.get('content-type')?.toLowerCase().includes('text/html') || !response.body) return 'unreachable';
      const reader = response.body.getReader(), chunks: Uint8Array[] = [];
      let size = 0;
      try {
        for (;;) {
          const { done, value } = await reader.read();
          if (done) break;
          size += value.byteLength;
          if (size > MAX_HTML_BYTES) { await reader.cancel(); return 'unreachable'; }
          chunks.push(value);
        }
      } finally { reader.releaseLock(); }
      const bytes = new Uint8Array(size); let offset = 0;
      for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.byteLength; }
      // Template contents stay inert: returned images, frames, scripts and styles are never mounted or fetched.
      const template = document.createElement('template'); template.innerHTML = new TextDecoder().decode(bytes);
      const next = identity(template.content, address);
      if (!next) return 'unreachable'; // Login pages, empty bodies and arbitrary 200s say nothing about this build.
      // A complete bootstrap on this origin can change its icons or entry family too. Styles alone still say nothing.
      return JSON.stringify(next) === JSON.stringify(bootstrap) ? 'same' : 'updated';
    } catch { return 'unreachable'; }
    finally { clearTimeout(limit); checking = undefined; }
  })();
}
