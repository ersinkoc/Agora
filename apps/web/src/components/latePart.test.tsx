// @vitest-environment jsdom
// t-19463: one file that did not come is not an update. Only another build on the hub is called one; with the same build the part is fetched
// once more, and if it stays away its place says so and its button brings it, without a reload of the window.
import { act, Suspense, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { capturePartFiles } from '../net/partFiles';
import { appUpdated, installPreloadErrorHandler } from '../net/preloadError';
import { deferredPart } from './deferredPart';
import { lazyPart, PartBoundary, UpdatedNotice } from './UpdatedNotice';

const hub = vi.hoisted(() => ({ says: 'same' as 'updated' | 'same' | 'unreachable' | 'its page' }));
vi.mock('../net/partFiles', async (original) => {
  const real = await original<typeof import('../net/partFiles')>();
  return { ...real, verifyPartFiles: async () => (hub.says === 'its page' ? real.verifyPartFiles() : hub.says) };
});
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement, root: Root;
const seen = new Set<string>();
let watch: MutationObserver;
beforeEach(() => {
  setLanguage('en'); appUpdated.reset(); hub.says = 'same'; seen.clear();
  host = document.body.appendChild(document.createElement('div')); root = createRoot(host);
  watch = new MutationObserver(() => { for (const a of ['data-part-updated', 'data-part-unavailable']) if (host.querySelector(`[${a}]`)) seen.add(a); });
  watch.observe(host, { childList: true, subtree: true });
  vi.spyOn(console, 'error').mockImplementation(() => {});
});
afterEach(() => { watch.disconnect(); act(() => root.unmount()); host.remove(); appUpdated.reset(); vi.restoreAllMocks(); });
const settle = async () => { for (let i = 0; i < 12; i++) await act(async () => { await Promise.resolve(); }); };
const gone = () => new TypeError('Failed to fetch dynamically imported module');
const here = { default: () => <p data-here="">here</p> };
const show = async (Late: ReturnType<typeof lazyPart>, around?: (note: ReactNode) => ReactNode) => {
  act(() => root.render(<><textarea defaultValue="an unsent draft" /><PartBoundary around={around}><Suspense fallback={<i data-wait="" />}><Late /></Suspense></PartBoundary><UpdatedNotice /></>));
  await settle();
};
const button = () => host.querySelector<HTMLButtonElement>('[data-part-unavailable] button');

describe('a late part that did not come', () => {
  it('comes at the second try while the hub has the same build, and nothing is said meanwhile', async () => {
    const load = vi.fn<() => Promise<typeof here>>().mockRejectedValueOnce(gone()).mockResolvedValue(here);
    await show(lazyPart(load));
    expect(host.querySelector('[data-here]')).not.toBeNull();
    expect(load).toHaveBeenCalledTimes(2);
    expect([...seen]).toEqual([]);
    expect(appUpdated.get()).toBe(false);
  });

  it('says so in its place when it stays away, and its button brings it beside an unsent draft', async () => {
    const load = vi.fn<() => Promise<typeof here>>().mockRejectedValueOnce(gone()).mockRejectedValueOnce(gone()).mockResolvedValue(here);
    await show(lazyPart(load));
    expect(host.querySelector('[data-part-unavailable]')?.textContent).toContain('This part could not be loaded');
    expect(host.querySelector('[data-part-updated], [data-updated-notice]')).toBeNull();
    expect(load).toHaveBeenCalledTimes(2); // no loop by itself
    const draft = host.querySelector('textarea')!; draft.value = 'keep this';
    act(() => button()!.click());
    await settle();
    expect(host.querySelector('[data-here]')).not.toBeNull();
    expect(host.querySelector('textarea')).toBe(draft);
    expect(draft.value).toBe('keep this');
    expect(appUpdated.get()).toBe(false);
  });

  it('says that Agora cannot be reached while the hub does not answer, and comes by itself when the network is back', async () => {
    hub.says = 'unreachable';
    const load = vi.fn<() => Promise<typeof here>>().mockRejectedValueOnce(gone()).mockResolvedValue(here);
    await show(lazyPart(load));
    expect(host.querySelector('[data-part-unavailable]')?.textContent).toContain('Cannot reach your Agora');
    expect(load).toHaveBeenCalledTimes(1);
    await act(async () => { window.dispatchEvent(new Event('online')); });
    await settle();
    expect(host.querySelector('[data-here]')).not.toBeNull();
    expect(appUpdated.get()).toBe(false);
  });

  it('offers a reload once the button did not bring it either and the hub answers: WebKit keeps a failed load', async () => {
    const load = vi.fn<() => Promise<typeof here>>().mockRejectedValue(gone());
    await show(lazyPart(load));
    expect(button()?.textContent).toBe('Retry now');
    act(() => button()!.click());
    await settle();
    expect(button()?.textContent).toBe('Reload');
    expect(host.querySelector('[data-part-unavailable]')?.textContent).toContain('This part could not be loaded');
    expect(appUpdated.get()).toBe(false);
    const asked = load.mock.calls.length;
    await settle();
    expect(load).toHaveBeenCalledTimes(asked); // no loop by itself
    // Without the hub a reload would lose the window.
    vi.spyOn(navigator, 'onLine', 'get').mockReturnValue(false);
    act(() => { window.dispatchEvent(new Event('online')); });
    await settle();
    expect(button()?.textContent).toBe('Retry now');
  });

  it('is drawn when it came although the page had begun to leave and stayed: a mailto: link, a download, a stopped load', async () => {
    const page = new EventTarget();
    installPreloadErrorHandler(page as unknown as Window);
    page.dispatchEvent(new Event('beforeunload')); // and no pageshow: the page never went
    try {
      const load = vi.fn<() => Promise<typeof here>>().mockResolvedValue(here);
      await show(lazyPart(load));
      expect(host.querySelector('[data-here]')).not.toBeNull();
      expect([...seen]).toEqual([]);
      expect(load).toHaveBeenCalledTimes(1);
    } finally { page.dispatchEvent(new Event('pageshow')); }
  });

  it('tries once more by itself when it is opened again', async () => {
    const load = vi.fn<() => Promise<typeof here>>().mockRejectedValueOnce(gone()).mockRejectedValueOnce(gone()).mockResolvedValue(here);
    const Late = lazyPart(load);
    await show(Late);
    expect(button()).not.toBeNull();
    act(() => root.render(null));
    await show(Late);
    expect(host.querySelector('[data-here]')).not.toBeNull();
    expect(load).toHaveBeenCalledTimes(3);
  });

  it('is called an update when the hub has another build, without a second fetch', async () => {
    hub.says = 'updated';
    const load = vi.fn<() => Promise<typeof here>>().mockRejectedValue(gone());
    await show(lazyPart(load));
    expect(host.querySelector('[data-part-updated]')?.textContent).toContain('Agora was updated. Reload to continue.');
    expect(host.querySelectorAll('[data-updated-notice]')).toHaveLength(1);
    expect(load).toHaveBeenCalledTimes(1);
  });

  it('is called an update also when the hub changes while its place says that it did not come', async () => {
    const load = vi.fn<() => Promise<typeof here>>().mockRejectedValue(gone());
    await show(lazyPart(load));
    hub.says = 'updated';
    act(() => button()!.click());
    await settle();
    expect(host.querySelector('[data-part-updated]')).not.toBeNull();
    expect(appUpdated.get()).toBe(true);
  });

  it('two parts of one page that fail together ask for the hub\'s page once, and each comes by its own button', async () => {
    hub.says = 'its page';
    const marks = '<link rel="manifest" href="/manifest.webmanifest"><link rel="icon" href="/icon.svg" type="image/svg+xml"><div id="root"></div><script type="module" src="/assets/index-a.js"></script>';
    const boot = document.body.appendChild(document.createElement('div')); boot.innerHTML = marks; capturePartFiles(); boot.remove();
    const asked = vi.fn(async () => new Response(marks, { headers: { 'content-type': 'text/html' } }));
    vi.stubGlobal('fetch', asked);
    try {
      const loads = [0, 1].map(() => vi.fn<() => Promise<typeof here>>().mockRejectedValueOnce(gone()).mockRejectedValueOnce(gone()).mockResolvedValue(here));
      const parts = loads.map((load) => lazyPart(load));
      act(() => root.render(<>{parts.map((Late, i) => <PartBoundary key={i}><Suspense fallback={null}><Late /></Suspense></PartBoundary>)}</>));
      await vi.waitFor(() => expect(host.querySelectorAll('[data-part-unavailable]')).toHaveLength(2));
      await settle();
      // Once for the first failure of both, once for the second: never once for each part.
      expect(asked.mock.calls.length).toBeLessThanOrEqual(2);
      expect(loads.map((load) => load.mock.calls.length)).toEqual([2, 2]);
      act(() => button()!.click());
      await settle();
      expect(host.querySelectorAll('[data-here]')).toHaveLength(1);
      expect(host.querySelectorAll('[data-part-unavailable]')).toHaveLength(1);
      act(() => button()!.click());
      await settle();
      expect(host.querySelectorAll('[data-here]')).toHaveLength(2);
      expect(appUpdated.get()).toBe(false);
    } finally { vi.unstubAllGlobals(); }
  });

  it('keeps what stands around a part that is a window of its own, and the room of a whole screen', async () => {
    const away = deferredPart(async (): Promise<{ Note: () => null }> => { throw gone(); });
    const Shop = away.part('Note', { around: (content) => <section title="shop">{content}</section> }), Screen = away.part('Note', { screen: true });
    act(() => root.render(<><Shop /><Screen /></>));
    await settle();
    expect(host.querySelector('section[title="shop"] [data-part-unavailable]')).not.toBeNull();
    expect(host.querySelectorAll('.part-updated--screen[data-part-unavailable]')).toHaveLength(1);
  });
});
