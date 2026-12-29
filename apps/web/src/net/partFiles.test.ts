// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { capturePartFiles, verifyPartFiles } from './partFiles';

const markers = '<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg" type="image/svg+xml">';
const html = (name = 'old') => `${markers}<div id="root"></div><script type="module" src="/assets/index-${name}.js"></script><link rel="stylesheet" href="/assets/index-${name}.css">`;
const response = (body: string) => new Response(body, { headers: { 'content-type': 'text/html' } });
let holder: HTMLElement;
beforeEach(() => {
  holder = document.createElement('div'); holder.innerHTML = html(); document.body.append(holder); capturePartFiles();
});
afterEach(() => { holder.remove(); vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.useRealTimers(); });

it('needs positive same-application bootstrap evidence; offline, blank, login, foreign script and redirect do not prove an update', async () => {
  const fetcher = vi.fn(); vi.stubGlobal('fetch', fetcher);
  fetcher.mockResolvedValueOnce(response(html())); expect(await verifyPartFiles()).toBe('same');
  fetcher.mockRejectedValueOnce(new TypeError('offline')); expect(await verifyPartFiles()).toBe('unreachable');
  for (const body of ['', '<form>Sign in</form>', '<div id="root"></div><script type="module" src="/assets/signin-new.js"></script>', '<div id="root"></div><script type="module" src="https://elsewhere.test/assets/index-new.js"></script>']) {
    fetcher.mockResolvedValueOnce(response(body)); expect(await verifyPartFiles()).toBe('unreachable');
  }
  fetcher.mockResolvedValueOnce({ ...response(html('new')), ok: true, redirected: true }); expect(await verifyPartFiles()).toBe('unreachable');
  fetcher.mockResolvedValueOnce(response(html('new'))); expect(await verifyPartFiles()).toBe('updated');
});

it('deduplicates concurrent failures, strips token query/fragment, and bounds the response body and request time', async () => {
  const before = location.href; history.replaceState(null, '', '/?token=private#/machines?view=jobs');
  capturePartFiles();
  const fetcher = vi.fn().mockResolvedValue(response(html('new'))); vi.stubGlobal('fetch', fetcher);
  try {
    const a = verifyPartFiles(), b = verifyPartFiles(); expect(a).toBe(b); expect(await a).toBe('updated');
    expect(fetcher).toHaveBeenCalledTimes(1);
    expect(fetcher.mock.calls[0]?.[0]).toBe(`${location.origin}/`);
    expect(fetcher.mock.calls[0]?.[1]).toMatchObject({ cache: 'no-store', credentials: 'same-origin', redirect: 'error', referrerPolicy: 'no-referrer' });
    fetcher.mockResolvedValueOnce(response('x'.repeat(513 * 1024))); expect(await verifyPartFiles()).toBe('unreachable');
    vi.useFakeTimers(); fetcher.mockImplementationOnce((_url, { signal }) => new Promise((_resolve, reject) => signal.addEventListener('abort', () => reject(new Error('aborted')))));
    const bounded = verifyPartFiles(); await vi.advanceTimersByTimeAsync(3001); expect(await bounded).toBe('unreachable');
  } finally { history.replaceState(null, '', before); }
});

it('requires nonempty same-origin bootstrap markers', async () => {
  const fetcher = vi.fn(); vi.stubGlobal('fetch', fetcher);
  for (const body of [
    '<link rel="icon" href="/vite.svg"><div id="root"></div><script type="module" src="/assets/index-other.js"></script>',
    html('other').replace('id="root"', 'id="another-root"'),
    html('other').replace('/manifest.webmanifest', 'https://elsewhere.test/manifest.webmanifest'),
    html('other').replace('/icon.svg', 'https://elsewhere.test/icon.svg'),
    html('other').replace(' href="/manifest.webmanifest"', ''),
    html('other').replace(' href="/icon.svg"', ''),
    html('other').replace('/manifest.webmanifest', ''),
    html('other').replace('/icon.svg', '  '),
  ]) {
    fetcher.mockResolvedValueOnce(response(body)); expect(await verifyPartFiles()).toBe('unreachable');
  }
});

it('recognizes a complete same-origin replacement when icons, application links or the entry family change', async () => {
  const fetcher = vi.fn(); vi.stubGlobal('fetch', fetcher);
  for (const body of [
    html().replace('/icon.svg', '/icon-next.svg'),
    html('new').replace('index-new.js', 'window-next.js'),
    html('new').replace('/manifest.webmanifest', '/next.webmanifest').replace('/icon.svg', '/icon-next.svg'),
    html('new') + '<link rel="icon" href="https://elsewhere.test/extra-icon.svg">',
  ]) {
    fetcher.mockResolvedValueOnce(response(body)); expect(await verifyPartFiles()).toBe('updated');
  }
});

it('does not call already-preloaded styles a replacement build when the bootstrap module name stayed the same', async () => {
  holder.insertAdjacentHTML('beforeend', '<link rel="stylesheet" href="/assets/windowMain-current.css">');
  capturePartFiles();
  vi.stubGlobal('fetch', vi.fn().mockResolvedValueOnce(response(html())).mockResolvedValueOnce(response(html().replace('index-old.css', 'index-new.css'))));
  expect(await verifyPartFiles()).toBe('same');
  expect(await verifyPartFiles()).toBe('same');
});
