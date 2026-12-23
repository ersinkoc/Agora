// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { busyCpu, heardCpu, quietSince, QUIET_MS, signed, UNHEARD_MS, useQuietMinutes, type LifeV } from './agentLife';
import { applyEvent, emptyView, tiles } from './view';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const T = 1_800_000_000_000, MIN = 60_000;

describe('the least processor use that is a sign', () => {
  it('a waiting program is not one: Claude Code whose tool sleeps (measured 3 to 9 of 1000 on ten cores)', () => {
    for (const p of [0, 3, 7, 9, 14]) expect(busyCpu(p, 10)).toBe(false);
    expect(busyCpu(15, 10)).toBe(true);
  });
  it('is the same share of one core on a small and a large machine, and never a single step', () => {
    expect(busyCpu(74, 2)).toBe(false);
    expect(busyCpu(75, 2)).toBe(true);
    expect(busyCpu(1, 256)).toBe(false);
    expect(busyCpu(2, 256)).toBe(true);
  });
  it('without a core count any use is one, no use is none', () => {
    expect(busyCpu(1, 0)).toBe(true);
    expect(busyCpu(0, 0)).toBe(false);
  });
});

describe('quietSince', () => {
  const life: LifeV = { signMs: T, cpuMs: T + 5 * MIN, tells: true };
  const at = T + 5 * MIN;
  it('is the time of the last sign once two minutes passed', () => {
    expect(quietSince({ ...life, cpuMs: T + QUIET_MS }, T + QUIET_MS - 1, true)).toBeUndefined();
    expect(quietSince({ ...life, cpuMs: T + QUIET_MS }, T + QUIET_MS, true)).toBe(T);
    expect(quietSince(life, at, true)).toBe(T);
  });
  it('never for an agent that does not work, or with a job of its own running', () => {
    expect(quietSince(life, at, false)).toBeUndefined();
    expect(quietSince(life, at, true, 1)).toBeUndefined();
  });
  it('never where the window cannot know: a kind that tells nothing, no processor figure, or none for a while', () => {
    expect(quietSince(undefined, at, true)).toBeUndefined();
    expect(quietSince({ ...life, tells: undefined }, at, true)).toBeUndefined();
    expect(quietSince({ ...life, cpuMs: undefined }, at, true)).toBeUndefined();
    expect(quietSince(life, life.cpuMs! + UNHEARD_MS, true)).toBe(T);
    expect(quietSince(life, life.cpuMs! + UNHEARD_MS + 1, true)).toBeUndefined();
  });
  it('a long silent tool that computes is not quiet; one that only waits is', () => {
    let builds = signed(undefined, T, true), sleeps = builds;
    for (let s = 10; s <= 600; s += 10) { builds = heardCpu(builds, T + s * 1000, 400, 10); sleeps = heardCpu(sleeps, T + s * 1000, 7, 10); }
    expect(quietSince(builds, T + 600_000, true)).toBeUndefined();
    expect(quietSince(sleeps, T + 600_000, true)).toBe(T);
  });
  it('a time in which the window heard nothing is not quiet: the machine was away, or this computer slept', () => {
    const before: LifeV = { signMs: T, cpuMs: T + MIN, tells: true };
    for (const back of [T + 11 * MIN, T + 61 * MIN]) {
      const l = heardCpu(before, back, 7, 10); // the first word after it, from a program that only waits
      expect(quietSince(l, back, true)).toBeUndefined();
      expect(quietSince(heardCpu(l, back + 2 * MIN, 7, 10), back + 2 * MIN, true)).toBe(back);
    }
    expect(heardCpu({ signMs: T, tells: true }, T + 9 * MIN, 7, 10).signMs, 'its use was not said before').toBe(T + 9 * MIN);
  });
  it('words a minute apart, the slowest a machine sends, still count up', () => {
    let l: LifeV = { signMs: T, cpuMs: T, tells: true };
    for (let m = 1; m <= 5; m++) l = heardCpu(l, T + m * MIN + m * 900, 7, 10);
    expect(quietSince(l, T + 5 * MIN + 5000, true)).toBe(T);
  });
});

describe('in the view', () => {
  beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(T); });
  afterEach(() => { vi.useRealTimers(); });
  it('an agent stopped and started again does not bring its old silence along', () => {
    const v = emptyView(); let seq = 0;
    const say = (body: string, fields: object) => applyEvent(v, ++seq, { producerId: 'n1', atMs: 5, body, [body]: { agentId: 'agent-1', ...fields } } as never);
    const working = () => { say('agentStateChanged', { to: 2 }); say('agentUsageReported', { usage: { outputTokens: 5 } }); say('agentResources', { cpuPermille: 7, memoryBytes: 1, processCount: 1 }); };
    say('agentStarted', { nodeId: 'n1', kind: 'claude-code', worktreeId: 'w' }); working();
    const old = tiles(v)[0]?.life; expect(old?.signMs).toBe(T);
    say('agentExited', { exitCode: 0 });
    vi.setSystemTime(T + 60 * MIN);
    say('agentStarted', { nodeId: 'n1', kind: 'claude-code', worktreeId: 'w' });
    say('agentResources', { cpuPermille: 7, memoryBytes: 1, processCount: 1 });
    expect(tiles(v)[0]?.life?.signMs).toBe(T + 60 * MIN);
  });
  it('hears answers, processor use and changes of state, at this window\'s time, and forgets them at the end', () => {
    const v = emptyView(); let seq = 0;
    const say = (body: string, fields: object, atMs = 5) => applyEvent(v, ++seq, { producerId: 'n1', atMs, body, [body]: { agentId: 'agent-1', ...fields } } as never);
    const life = () => tiles(v)[0]?.life;
    say('agentStarted', { nodeId: 'n1', kind: 'claude-code', worktreeId: 'w' });
    expect(life()).toBeUndefined();
    say('agentStateChanged', { state: 1 });
    expect(life()).toEqual({ signMs: T });
    vi.setSystemTime(T + 1000); say('agentUsageReported', { inputTokens: 5, outputTokens: 5, model: 'm' });
    expect(life()).toEqual({ signMs: T + 1000, tells: true });
    vi.setSystemTime(T + 2000); say('agentResources', { cpuPermille: 0, memoryBytes: 9, processes: 1, atMs: 1 });
    expect(life()).toEqual({ signMs: T + 1000, cpuMs: T + 2000, tells: true });
    vi.setSystemTime(T + 3000); say('agentStateChanged', { state: 1 });
    expect(life()?.signMs).toBe(T + 1000);
    say('agentExited', { exitCode: 0 });
    expect(life()).toBeUndefined();
  });
});

describe('useQuietMinutes', () => {
  let hidden = false, drawn = 0;
  beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(T); hidden = false; drawn = 0; Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => (hidden ? 'hidden' : 'visible') }); });
  afterEach(() => { vi.useRealTimers(); });
  const life: LifeV = { signMs: T, cpuMs: T, tells: true };
  function Place({ state = 'working', life: l = life }: { state?: string; life?: LifeV }) { drawn++; return <b>{useQuietMinutes({ state, life: l })}</b>; }
  const show = (n: number, props: object = {}) => {
    const host = document.createElement('div'); const root = createRoot(host);
    act(() => root.render(<>{Array.from({ length: n }, (_, i) => <Place key={i} {...props} />)}</>));
    return { host, root };
  };
  const heardAt = (ms: number): LifeV => ({ ...life, cpuMs: ms });

  it('counts whole minutes from two on, with one timer for fifty agents, and draws only at a new number', () => {
    const { host, root } = show(50, { life: heardAt(T + 3 * MIN) });
    expect(vi.getTimerCount()).toBe(1);
    act(() => { vi.advanceTimersByTime(110_000); });
    expect(drawn).toBe(50);
    act(() => { vi.advanceTimersByTime(10_000); });
    expect(host.querySelector('b')?.textContent).toBe('2');
    expect(drawn).toBe(100);
    act(() => { vi.advanceTimersByTime(60_000); });
    expect(host.querySelector('b')?.textContent).toBe('3');
    expect(drawn).toBe(150);
    act(() => root.unmount());
    expect(vi.getTimerCount()).toBe(0);
  });

  it('has no timer in a hidden page or for an agent that does not work, and is right at once when the page is back', () => {
    const idle = show(1, { state: 'idle' });
    expect(vi.getTimerCount()).toBe(0);
    act(() => idle.root.unmount());
    const { host, root } = show(1, { life: heardAt(T + 4 * MIN) });
    act(() => { hidden = true; document.dispatchEvent(new Event('visibilitychange')); });
    expect(vi.getTimerCount()).toBe(0);
    vi.setSystemTime(T + 4 * MIN);
    act(() => { hidden = false; document.dispatchEvent(new Event('visibilitychange')); });
    expect(host.textContent).toBe('4');
    act(() => root.unmount());
  });
});
