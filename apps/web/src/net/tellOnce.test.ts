// t-13718: one computer tells once (net/tellOnce.ts). The windows of one browser share one lock manager, as they share an origin.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fakeLocks } from './fakeLocks';
import { ASK_WITHIN_MS, SETTLE_MS, teller, tellScope, type Locks } from './tellOnce';

const settle = () => new Promise((r) => setTimeout(r, 0));
const SCOPE = tellScope('https://hub.test:7444', 'person-1');

afterEach(() => { vi.useRealTimers(); });

describe('one computer tells once', () => {
  it('a window in the background does not tell while another window of the same hub and person is in front', async () => {
    const locks = fakeLocks();
    const a = teller(SCOPE, locks);
    const b = teller(SCOPE, locks);
    a.front(true);
    await settle();
    expect(await b.mayTell()).toBe(false);
    a.front(false);
    await settle();
    expect(await a.mayTell() || await b.mayTell()).toBe(true);
  });

  it('of two windows in the background exactly one tells, and the other takes over when it closes', async () => {
    const locks = fakeLocks();
    const a = teller(SCOPE, locks);
    const b = teller(SCOPE, locks);
    await settle();
    expect([await a.mayTell(), await b.mayTell()]).toEqual([true, false]);
    a.stop(); // the window was closed
    await settle();
    expect(await b.mayTell()).toBe(true);
  });

  it('a window that just left the front is not silenced by its own front lock, still on its way back', async () => {
    const locks = fakeLocks();
    const a = teller(SCOPE, locks);
    a.front(true);
    await settle();
    a.front(false);
    expect(await a.mayTell()).toBe(true);
  });

  it('the windows of another person, or of another hub, never silence these', async () => {
    const locks = fakeLocks();
    const other = teller(tellScope('https://hub.test:7444', 'person-2'), locks);
    const otherHub = teller(tellScope('https://other.test:7444', 'person-1'), locks);
    const mine = teller(SCOPE, locks);
    other.front(true);
    otherHub.front(true);
    await settle();
    expect(await mine.mayTell()).toBe(true);
  });

  it('nothing is lost by order: the window that holds the telling looks again once no window is in front (to the background, closed, crashed)', async () => {
    for (const leave of ['background', 'closed', 'crashed'] as const) {
      const locks = fakeLocks();
      let chances = 0;
      const b = teller(SCOPE, locks, () => { chances++; }); // opened first: it holds the telling
      await settle();
      const a = teller(SCOPE, locks);
      a.front(true);
      await settle();
      const before = chances;
      expect(await b.mayTell()).toBe(false); // the person looks at A
      if (leave === 'background') a.front(false); else a.stop(); // a crash gives its locks back as a close does
      await new Promise((r) => setTimeout(r, SETTLE_MS + 50)); // the front had time to pass to another window
      expect(chances).toBe(before + 1);
      expect(await b.mayTell()).toBe(true);
    }
  });

  it('a window gets a chance to tell when the telling passes to it', async () => {
    const locks = fakeLocks();
    const a = teller(SCOPE, locks);
    let chances = 0;
    teller(SCOPE, locks, () => { chances++; });
    await settle();
    expect(chances).toBe(0);
    a.stop();
    await settle();
    expect(chances).toBe(1);
  });

  it('a window that cannot tell (its link lost, safe mode) gives the telling back, so a live one tells; and takes it again in turn', async () => {
    const locks = fakeLocks();
    const lost = teller(SCOPE, locks); // opened first
    const live = teller(SCOPE, locks);
    await settle();
    expect(await live.mayTell()).toBe(false);
    lost.active(false);
    await settle();
    expect(await live.mayTell()).toBe(true);
    expect(await lost.mayTell()).toBe(false);
    lost.front(true); // in front without a link: it does not know of new requests, so it holds no front lock either
    await settle();
    expect(locks.heldNames()).not.toContain(`agora-front:${SCOPE}`);
    lost.active(true);
    live.stop();
    const third = teller(SCOPE, locks);
    await settle();
    expect(await third.mayTell()).toBe(false); // back in front with its link: the others in the background say nothing
    lost.front(false);
    await settle();
    expect(await lost.mayTell()).toBe(true); // and it holds the telling again
    expect(await third.mayTell()).toBe(false);
  });

  it('going from one window to another (A loses the focus, D has it 50 ms later): neither A nor the window that tells says anything', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance', 'Date'] });
    const locks = fakeLocks();
    let chances = 0;
    const b = teller(SCOPE, locks, () => { chances++; }); // tells, in the background
    const a = teller(SCOPE, locks);
    const d = teller(SCOPE, locks);
    a.front(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(await b.mayTell()).toBe(false);
    const was = chances;
    a.front(false);
    const asked = a.mayTell(); // A's layer looks again as it leaves the front
    await vi.advanceTimersByTimeAsync(50);
    d.front(true);
    await vi.advanceTimersByTimeAsync(SETTLE_MS * 2);
    expect(await asked).toBe(false);
    expect(chances).toBe(was + 1); // B looks again after the front settled ...
    expect(await b.mayTell()).toBe(false); // ... and sees D in front
  });

  it('A loses the focus and no window has it after: told once, by the window that tells', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance', 'Date'] });
    const locks = fakeLocks();
    let chances = 0;
    const b = teller(SCOPE, locks, () => { chances++; });
    const a = teller(SCOPE, locks);
    a.front(true);
    await vi.advanceTimersByTimeAsync(0);
    expect(await b.mayTell()).toBe(false);
    const was = chances;
    a.front(false);
    const asked = a.mayTell();
    await vi.advanceTimersByTimeAsync(SETTLE_MS * 2);
    expect(chances).toBe(was + 1);
    expect([await asked, await b.mayTell()]).toEqual([false, true]);
  });

  it('turned off and on again before its lock was back, a window still holds the telling', async () => {
    const locks = fakeLocks();
    const w = teller(SCOPE, locks);
    await settle();
    w.active(false);
    w.active(true);
    await settle();
    const later = teller(SCOPE, locks);
    await settle();
    expect([await w.mayTell(), await later.mayTell()]).toEqual([true, false]);
  });

  it('without Web Locks every window tells, as before', async () => {
    expect(await teller(SCOPE, undefined).mayTell()).toBe(true);
  });

  it('when in doubt it tells: a query that fails, or has no answer within a second', async () => {
    const failing: Locks = { request: () => new Promise(() => {}), query: () => Promise.reject(new Error('no')) };
    expect(await teller(SCOPE, failing).mayTell()).toBe(true);
    vi.useFakeTimers();
    const silent: Locks = { request: () => new Promise(() => {}), query: () => new Promise(() => {}) };
    const asked = teller(SCOPE, silent).mayTell();
    await vi.advanceTimersByTimeAsync(ASK_WITHIN_MS);
    expect(await asked).toBe(true);
  });

  it('a request that throws at once leaves the window telling', async () => {
    const throwing: Locks = { request: () => { throw new Error('SecurityError'); }, query: async () => ({ held: [] }) };
    const w = teller(SCOPE, throwing);
    w.front(true);
    expect(await w.mayTell()).toBe(true);
  });
});
