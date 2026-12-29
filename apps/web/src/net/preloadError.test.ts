// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { appUpdated, installPreloadErrorHandler, quietly } from './preloadError';
const CSS = new Error('Unable to preload CSS for http://hub/assets/TerminalView-1.css');
const SCRIPT = new TypeError('Failed to fetch dynamically imported module: http://hub/assets/TerminalView-1.js');
let fixture: HTMLElement;
const html = (name: string) => `<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg" type="image/svg+xml"><div id="root"></div><script type="module" src="/assets/index-${name}.js"></script>`;
const changed = () => new Response(html('new'), { headers: { 'content-type': 'text/html' } });
function host() {
  const target = new EventTarget(); installPreloadErrorHandler(target as unknown as Window);
  return (type: string, payload: unknown = CSS) => { const event = Object.assign(new Event(type, { cancelable: true }), { payload }); target.dispatchEvent(event); return event; };
}
const settle = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
beforeEach(() => {
  appUpdated.reset(); fixture = document.createElement('div'); fixture.innerHTML = html('old'); document.body.append(fixture);
  vi.stubGlobal('fetch', vi.fn().mockImplementation(() => Promise.resolve(changed())));
});
afterEach(() => { fixture.remove(); vi.unstubAllGlobals(); });
describe('installPreloadErrorHandler', () => {
  it('takes all errors quietly while departing, including empty-module-producing JS cancellation', async () => {
    for (const leave of ['beforeunload', 'pagehide']) {
      const fire = host(); fire(leave);
      expect(fire('vite:preloadError').defaultPrevented).toBe(true);
      expect(fire('vite:preloadError', SCRIPT).defaultPrevented).toBe(true); await settle(); expect(appUpdated.get()).toBe(false);
    }
    expect(fetch).not.toHaveBeenCalled();
  });
  it('takes active CSS as before, leaves JS rejected, and marks a confirmed changed bootstrap once', async () => {
    const fire = host(), heard = vi.fn(), stop = appUpdated.subscribe(heard);
    expect(fire('vite:preloadError').defaultPrevented).toBe(true);
    expect(fire('vite:preloadError', SCRIPT).defaultPrevented).toBe(false); expect(appUpdated.get()).toBe(false);
    await settle(); expect(appUpdated.get()).toBe(true); expect(heard).toHaveBeenCalledTimes(1); stop();
  });
  it('does not call an offline or unchanged bootstrap an update', async () => {
    const fire = host(); vi.mocked(fetch).mockRejectedValueOnce(new TypeError('offline'));
    fire('vite:preloadError'); await settle(); expect(appUpdated.get()).toBe(false);
    vi.mocked(fetch).mockResolvedValueOnce(new Response(html('old'), { headers: { 'content-type': 'text/html' } }));
    fire('vite:preloadError'); await settle(); expect(appUpdated.get()).toBe(false);
  });
  it('resumes checking after back-forward cache return and ignores a late diagnosis after pagehide', async () => {
    const fire = host(); fire('vite:preloadError'); fire('pagehide'); await settle(); expect(appUpdated.get()).toBe(false);
    fire('pageshow'); fire('vite:preloadError'); await settle(); expect(appUpdated.get()).toBe(true);
  });
  it('a background preload alone stays quiet', async () => {
    const fire = host(); await quietly(async () => { fire('vite:preloadError'); }); await settle();
    expect(appUpdated.get()).toBe(false); expect(fetch).not.toHaveBeenCalled();
  });
  it('keeps the window-wide notice for an ordinary script failure only when the bootstrap really changed', async () => {
    const fire = host();
    vi.mocked(fetch).mockResolvedValueOnce(new Response(html('old'), { headers: { 'content-type': 'text/html' } }));
    fire('vite:preloadError', SCRIPT); await settle(); expect(appUpdated.get()).toBe(false);
    fire('vite:preloadError', SCRIPT); await settle(); expect(appUpdated.get()).toBe(true);
  });
});
