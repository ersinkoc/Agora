// @vitest-environment jsdom
// t-19508: a refused stylesheet of a late part is asked for again, in its own place, and never on another build.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { watchBundle } from './bundleUpdate';
import { forgetLostStyles, STYLE_WAITS } from './lateStyles';
import { appUpdated, installPreloadErrorHandler, quietly } from './preloadError';

const hub = vi.hoisted(() => ({ build: 'same' as 'same' | 'updated' | 'unreachable', asked: 0 }));
vi.mock('./partFiles', () => ({ capturePartFiles: () => {}, verifyPartFiles: async () => { hub.asked += 1; return hub.build; } }));

const OFFICE = 'http://localhost:3000/assets/Office-1.css';
const settle = () => vi.advanceTimersByTimeAsync(0);
const order = () => [...document.head.querySelectorAll<HTMLLinkElement>('link[rel="stylesheet"]')].map((l) => l.href.replace(/^.*\//, ''));
const link = (name = 'Office-1') => document.head.querySelector<HTMLLinkElement>(`link[href="/assets/${name}.css"]`)!;
const answer = (type: 'load' | 'error', name?: string) => link(name).dispatchEvent(new Event(type));
function start() {
  const host = new EventTarget();
  installPreloadErrorHandler(host as unknown as Window);
  return {
    refuse: (address = OFFICE) => {
      const e = Object.assign(new Event('vite:preloadError', { cancelable: true }), { payload: new Error(`Unable to preload CSS for ${address}`) });
      host.dispatchEvent(e);
      return e.defaultPrevented;
    },
    fire: (type: string, more = {}) => host.dispatchEvent(Object.assign(new Event(type), more)),
  };
}

beforeEach(() => {
  vi.useFakeTimers();
  hub.build = 'same'; hub.asked = 0; appUpdated.reset();
  document.head.innerHTML = ['index-1', 'Office-1', 'FlowBoard-1'].map((n) => `<link rel="stylesheet" crossorigin="" href="/assets/${n}.css">`).join('');
});
afterEach(() => { forgetLostStyles(); document.head.replaceChildren(); vi.useRealTimers(); });

describe('a refused stylesheet of a late part (t-19508)', () => {
  it('is asked for again at once, in its own place, and no other one is', async () => {
    const { refuse } = start(), first = link(), others = [link('index-1'), link('FlowBoard-1')];
    expect(refuse()).toBe(true);
    await settle();
    expect(link()).not.toBe(first);
    expect(link().crossOrigin).toBe('');
    expect(order()).toEqual(['index-1.css', 'Office-1.css', 'FlowBoard-1.css']);
    expect([link('index-1'), link('FlowBoard-1')]).toEqual(others);
    const second = link();
    answer('load');
    await vi.advanceTimersByTimeAsync(60_000);
    expect(link()).toBe(second);
    expect(appUpdated.get()).toBe(false);
  });

  it('is asked for a bounded number of times, then once more when the network or the hub is back', async () => {
    const { refuse, fire } = start();
    refuse();
    await settle();
    for (const wait of STYLE_WAITS) {
      const before = link();
      answer('error');
      await vi.advanceTimersByTimeAsync(wait - 1);
      expect(link()).toBe(before);
      await vi.advanceTimersByTimeAsync(1);
      expect(link()).not.toBe(before);
    }
    const bundle = watchBundle(undefined);
    bundle.link(true);
    for (const back of [() => fire('online'), () => { bundle.link(false); bundle.link(true); }, () => fire('pageshow', { persisted: true })]) {
      answer('error');
      const rests = link();
      await vi.advanceTimersByTimeAsync(600_000);
      expect(link()).toBe(rests);
      back();
      await settle();
      expect(link()).not.toBe(rests);
    }
    answer('load');
    const came = link();
    fire('online');
    await settle();
    expect(link()).toBe(came);
  });

  it('is asked for again when the page only seemed to leave, and not before it would be gone', async () => {
    const { refuse, fire } = start(), first = link();
    fire('beforeunload');
    expect(refuse()).toBe(true);
    await vi.advanceTimersByTimeAsync(STYLE_WAITS[0] - 1);
    expect(link()).toBe(first);
    expect(hub.asked).toBe(0);
    await vi.advanceTimersByTimeAsync(1);
    expect(link()).not.toBe(first);
    expect(appUpdated.get()).toBe(false);
  });

  it('is asked for again after a fetch ahead of its use, which stays quiet, and so is the next one', async () => {
    const { refuse } = start(), first = link(), flow = link('FlowBoard-1');
    await quietly(async () => { expect(refuse()).toBe(true); expect(refuse('/assets/FlowBoard-1.css')).toBe(true); });
    await settle();
    expect(link()).not.toBe(first);
    expect(link('FlowBoard-1')).not.toBe(flow);
    hub.build = 'updated';
    await quietly(async () => { refuse('/assets/index-1.css'); });
    await settle();
    expect(appUpdated.get()).toBe(false);
  });

  it('is not asked for on another build: the notice is the answer, also when the build changes between two tries', async () => {
    const { refuse } = start(), first = link();
    hub.build = 'updated';
    refuse();
    await settle();
    expect(link()).toBe(first);
    expect(appUpdated.get()).toBe(true);
    hub.build = 'same';
    refuse();
    await settle();
    const second = link();
    expect(second).not.toBe(first);
    hub.build = 'updated';
    answer('error');
    await vi.advanceTimersByTimeAsync(60_000);
    expect(link()).toBe(second);
  });

  it('is asked for while the hub does not answer, as its own page may be refused too', async () => {
    const { refuse } = start(), first = link();
    hub.build = 'unreachable';
    refuse();
    await settle();
    expect(link()).not.toBe(first);
  });
});
