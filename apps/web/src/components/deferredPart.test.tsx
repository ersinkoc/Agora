// @vitest-environment jsdom
// t-15604: a place of the window as a part of its own: drawn at once when it is in, never started anew when it comes in, quiet when a fetch
// ahead of its use fails, and saying so in its place when it is opened and its file is gone.
import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { appUpdated, installPreloadErrorHandler, quietly } from '../net/preloadError';
import { deferredPart } from './deferredPart';

// What the hub's own page proves about this build (partFiles.test.ts): here a replacement build, so only the quiet fetch keeps it unsaid.
const proof = vi.hoisted(() => ({ result: 'updated' as 'updated' | 'same' }));
vi.mock('../net/partFiles', () => ({ capturePartFiles: () => {}, verifyPartFiles: async () => proof.result }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function Note({ name }: { name: string }) {
  const [text, setText] = useState('');
  return <label>{name}<input value={text} onChange={(e) => setText(e.target.value)} /></label>;
}
const page = { Note, words: 'not a component' };

let host: HTMLDivElement;
let root: ReturnType<typeof createRoot>;
beforeEach(() => { host = document.body.appendChild(document.createElement('div')); root = createRoot(host); appUpdated.reset(); });
afterEach(() => { act(() => root.unmount()); host.remove(); appUpdated.reset(); vi.restoreAllMocks(); });
const type = (value: string) => act(() => {
  const input = host.querySelector('input')!;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, value);
  input.dispatchEvent(new Event('input', { bubbles: true }));
});

describe('a place loaded as a part of its own (t-15604)', () => {
  it('is drawn at once when it was fetched ahead, and is fetched once', async () => {
    const load = vi.fn(async () => page);
    const place = deferredPart(load);
    const Place = place.part('Note');
    await Promise.all([place.preload(), place.preload()]);
    act(() => root.render(<Place name="phone" />));
    expect(host.textContent).toBe('phone');
    expect(load).toHaveBeenCalledTimes(1);
  });

  it('keeps what was typed in it when it is drawn again after it came in', async () => {
    let come = (_: typeof page) => {};
    const place = deferredPart(() => new Promise<typeof page>((r) => { come = r; }));
    const Place = place.part('Note', { fallback: <i>wait</i> });
    act(() => root.render(<Place name="one" />));
    expect(host.textContent).toBe('wait');
    await act(async () => come(page));
    expect(host.textContent).toBe('one');
    type('half a sentence');
    act(() => root.render(<Place name="two" />));
    expect(host.textContent).toBe('two');
    expect(host.querySelector('input')!.value).toBe('half a sentence');
  });

  it('says nothing when a fetch ahead fails, and draws the place when the next one comes', async () => {
    const load = vi.fn<() => Promise<typeof page>>().mockRejectedValueOnce(new Error('the network is away')).mockResolvedValue(page);
    const place = deferredPart(load);
    await place.preload();
    expect(appUpdated.get()).toBe(false);
    const Place = place.part('Note');
    await act(async () => root.render(<Place name="phone" />));
    expect(host.textContent).toBe('phone');
  });

  it.each([['its file is gone', () => Promise.reject(new Error('404'))], ['it came as an empty module', () => Promise.resolve(undefined as unknown as typeof page)]])(
    'says in its place that Agora was updated when it is opened and %s', async (_why, load) => {
      vi.spyOn(console, 'error').mockImplementation(() => {});
      const Place = deferredPart<typeof page>(load).part('Note');
      await act(async () => root.render(<><b>the frame</b><Place name="phone" /></>));
      expect(host.querySelector('[data-part-updated]')).not.toBeNull();
      expect(host.textContent).toContain('the frame');
      expect(appUpdated.get()).toBe(true);
    });
});

describe('a fetch ahead of its use (t-15604)', () => {
  const failed = (host: EventTarget, message: string) => {
    const e = Object.assign(new Event('vite:preloadError', { cancelable: true }), { payload: new Error(message) });
    host.dispatchEvent(e);
    return e.defaultPrevented;
  };
  it('says nothing and leaves a script\'s error while it goes on; afterwards as before', async () => {
    const target = new EventTarget();
    installPreloadErrorHandler(target as unknown as Window);
    await expect(quietly(async () => {
      // A stylesheet's is taken: it is asked for again (net/lateStyles.ts), and the helper goes on to the next one (t-19508).
      expect(failed(target, 'Unable to preload CSS for /assets/x.css')).toBe(true);
      expect(failed(target, 'Failed to fetch dynamically imported module: /assets/x.js')).toBe(false);
      throw new Error('gone');
    })).rejects.toThrow('gone');
    await Promise.resolve();
    expect(appUpdated.get()).toBe(false);
    // Afterwards the error is taken, and it says "updated" only when the hub's page proves another build (t-17036).
    proof.result = 'same';
    expect(failed(target, 'Unable to preload CSS for /assets/x.css')).toBe(true);
    await new Promise((done) => setTimeout(done));
    expect(appUpdated.get()).toBe(false);
    proof.result = 'updated';
    expect(failed(target, 'Unable to preload CSS for /assets/x.css')).toBe(true);
    await vi.waitFor(() => expect(appUpdated.get()).toBe(true));
  });
});

describe('a part that is a window over the page (t-15604)', () => {
  it('keeps what stands around it while it waits and when it is gone, with the part\'s own props', async () => {
    let come = (_: typeof page) => {};
    const Waiting = deferredPart(() => new Promise<typeof page>((r) => { come = r; })).part('Note', { fallback: <i>wait</i>, around: (content, { name }) => <section title={name}>{content}</section> });
    act(() => root.render(<Waiting name="shop" />));
    expect(host.querySelector('section[title="shop"]')?.textContent).toBe('wait');
    await act(async () => come(page));
    expect(host.querySelector('section')).toBeNull();
    expect(host.textContent).toBe('shop');
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const Gone = deferredPart(async (): Promise<typeof page> => { throw new TypeError('Failed to fetch dynamically imported module: /assets/x.js'); })
      .part('Note', { around: (content, { name }) => <section title={name}>{content}</section> });
    await act(async () => root.render(<Gone name="shop" />));
    expect(host.querySelector('section[title="shop"] [data-part-updated]')).not.toBeNull();
  });
});
