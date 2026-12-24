// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatSource } from '../net/chat';
import { PromptBox } from './PromptBox';

// t-13964 (found in t-13780's walk C): an ended chat agent whose conversation the window does not have (its machine away, or its node
// restarted) said "Nothing said yet. Tell it what to do below." above "This agent has ended, so it cannot take a request.": the window
// invited a request it then refused. An ended agent is never invited to take one; with its machine away the chat says when it shows.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const ended: AgentTileModel = { id: 'n1/a-1', machineId: 'n1', name: 'one', accent: '#fff', machine: 'laptop', workspace: '/w', state: 'finished', preview: '', terminal: false, closed: true };
const empty: ChatSource = { connect(on) { on([], true); return { close() {} }; } };
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const text = () => (host.textContent ?? '').replace(/[\u2068\u2069]/g, '');
const draw = async (props: Partial<Parameters<typeof PromptBox>[0]>) => {
  act(() => root.render(<PromptBox agent={ended} send={async () => true} {...props} />));
  await flush();
};

describe('an ended chat agent with nothing to show', () => {
  it('is never invited to take a request', async () => {
    await draw({ source: empty });
    expect(text()).not.toContain('Tell it what to do');
    expect(text()).toContain('Nothing said yet.');
    expect(text()).toContain('This agent has ended, so it cannot take a request.');
  });

  it('without a conversation source either', async () => {
    await draw({});
    expect(text()).not.toContain('Tell it what to do');
    expect(text()).toContain('This agent works through requests, not a terminal.');
  });

  it('says when its conversation shows while its machine is away', async () => {
    await draw({ source: empty, machineAway: true });
    expect(text()).toContain('Shown when laptop is back.');
    expect(text()).not.toContain('Nothing said yet');
    expect(text()).not.toContain('Tell it what to do');
  });

  it('a running agent is still invited, as before', async () => {
    act(() => root.render(<PromptBox agent={{ ...ended, closed: false, state: 'idle' }} send={async () => true} source={empty} />));
    await flush();
    expect(host.querySelector('textarea')).not.toBeNull();
  });
});

describe("an ended agent's conversation, read from its machine when its first answer is empty (agent-305)", () => {
  const entry = (id: number, text: string) => ({ id, atMs: id, role: 'agent' as const, kind: 'text' as const, text, path: '' });
  // A source whose snapshot is empty and whose `older` is answered by hand.
  const reading = () => {
    const asks: number[] = [];
    let answer: ((r: { lines: ReturnType<typeof entry>[]; more: boolean }) => void) | undefined;
    let refuse: ((e: Error) => void) | undefined;
    const source: ChatSource = {
      connect(on) { on([], true); return { close() {} }; },
      older(before) { asks.push(before); return new Promise((ok, no) => { answer = ok; refuse = no; }); },
    };
    return { source, asks, answer: (lines: ReturnType<typeof entry>[], more = false) => act(async () => { answer?.({ lines, more }); await Promise.resolve(); }),
      refuse: () => act(async () => { refuse?.(new Error('chat.history_unavailable')); await Promise.resolve(); }) };
  };

  it('asks once from the newest, says it is loading meanwhile, then shows what came', async () => {
    const r = reading();
    await draw({ source: r.source });
    expect(r.asks).toEqual([0]);
    expect(text()).toContain('Loading earlier messages');
    expect(text()).not.toContain('Nothing said yet');
    await r.answer([entry(50, 'kept words'), entry(51, 'more kept words')], true);
    expect(text()).toContain('kept words');
    expect(text()).not.toContain('Nothing said yet');
    expect(r.asks).toEqual([0]);
    // "Load earlier" goes on from the oldest entry that came.
    const older = host.querySelector<HTMLButtonElement>('[data-older]');
    expect(older).not.toBeNull();
    act(() => older!.click());
    expect(r.asks).toEqual([0, 50]);
  });

  it('says "Nothing said yet." only once its machine answered with nothing', async () => {
    const r = reading();
    await draw({ source: r.source });
    await r.answer([]);
    expect(text()).toContain('Nothing said yet.');
  });

  it('says it could not be read on a refusal, not that nothing was said; and asks again once its machine is back', async () => {
    const r = reading();
    await draw({ source: r.source });
    await r.refuse();
    expect(text()).toContain("This agent's conversation could not be read from its machine.");
    expect(text()).not.toContain('Nothing said yet');
    await draw({ source: r.source, machineAway: true });
    expect(text()).toContain('Shown when laptop is back.');
    await draw({ source: r.source, machineAway: false });
    expect(r.asks).toEqual([0, 0]);
  });

  it('asks again once the machine is back, even when the first ask is refused after the machine went (agent-305)', async () => {
    const r = reading();
    await draw({ source: r.source });
    await draw({ source: r.source, machineAway: true });
    await r.refuse(); // the first ask's refusal, late
    await draw({ source: r.source, machineAway: false });
    expect(r.asks).toEqual([0, 0]);
    expect(text()).toContain('Loading earlier messages');
    await r.answer([entry(7, 'kept after all')]);
    expect(text()).toContain('kept after all');
  });

  it("the same when the window's own link was lost", async () => {
    const r = reading();
    await draw({ source: r.source });
    await draw({ source: r.source, stale: true });
    await r.refuse();
    await draw({ source: r.source, stale: false });
    expect(r.asks).toEqual([0, 0]);
    expect(text()).not.toContain('could not be read');
  });

  it('offers to try again when it could not be read', async () => {
    const r = reading();
    await draw({ source: r.source });
    await r.refuse();
    const again = host.querySelector<HTMLButtonElement>('[data-ended-retry]');
    expect(again?.textContent).toBe('Try again');
    expect(again?.classList.contains('pointer-coarse:min-h-11')).toBe(true);
    act(() => again!.click());
    await flush();
    expect(r.asks).toEqual([0, 0]);
    expect(text()).toContain('Loading earlier messages');
  });

  it('says it could not be read when no answer comes in time', async () => {
    vi.useFakeTimers();
    try {
      const r = reading();
      await draw({ source: r.source });
      act(() => { vi.advanceTimersByTime(10_001); });
      expect(text()).toContain("This agent's conversation could not be read from its machine.");
    } finally { vi.useRealTimers(); }
  });

  it('a running agent is never asked this way', async () => {
    const r = reading();
    act(() => root.render(<PromptBox agent={{ ...ended, closed: false, state: 'idle' }} send={async () => true} source={r.source} />));
    await flush();
    expect(r.asks).toEqual([]);
  });
});

describe('an older node that no longer knows the ended agent, or never answers (agent-317, agent-305)', () => {
  const UNREAD = "This agent's conversation could not be read from its machine.";
  // A source whose subscription never answers; `refuse` plays the node refusing it, as net/live.ts passes a refusal on.
  const silent = () => {
    let refused: ((code: string) => void) | undefined;
    let onLines: ((lines: never[], replace: boolean) => void) | undefined;
    const source: ChatSource = { connect(on, onRefused) { onLines = on; refused = onRefused; return { close() {} }; }, older: async () => ({ lines: [], more: false }) };
    return { source, refuse: (code: string) => act(() => refused?.(code)), answer: () => act(() => onLines?.([], true)) };
  };

  it('a subscription that never answers ends the wait after 10 s, and says it could not be read, not that nothing was said', async () => {
    vi.useFakeTimers();
    try {
      const s = silent();
      await draw({ source: s.source });
      expect(text()).toContain('Loading earlier messages');
      act(() => { vi.advanceTimersByTime(9_000); });
      expect(text()).toContain('Loading earlier messages');
      act(() => { vi.advanceTimersByTime(1_001); });
      expect(text()).toContain(UNREAD);
      expect(text()).not.toContain('Nothing said yet');
      expect(text()).not.toContain('Loading earlier messages');
      // Try again waits once more.
      act(() => host.querySelector<HTMLButtonElement>('[data-ended-retry]')!.click());
      expect(text()).toContain('Loading earlier messages');
    } finally { vi.useRealTimers(); }
  });

  it('a refusal as agent.not_found ends it at once; another refusal (the machine away) does not', async () => {
    const s = silent();
    await draw({ source: s.source });
    s.refuse('node.offline');
    expect(text()).toContain('Loading earlier messages');
    s.refuse('agent.not_found');
    expect(text()).toContain(UNREAD);
    expect(text()).not.toContain('Nothing said yet');
    // An answer that comes later still shows: here an empty one, which goes on to read the machine's file as before.
    s.answer();
    await flush();
    expect(text()).not.toContain(UNREAD);
  });

  it('a running agent whose subscription is refused or silent waits as before', async () => {
    vi.useFakeTimers();
    try {
      const s = silent();
      act(() => root.render(<PromptBox agent={{ ...ended, closed: false, state: 'idle' }} send={async () => true} source={s.source} />));
      await flush();
      s.refuse('agent.not_found');
      act(() => { vi.advanceTimersByTime(20_000); });
      expect(text()).not.toContain(UNREAD);
      expect(host.querySelector('textarea')).not.toBeNull();
    } finally { vi.useRealTimers(); }
  });
});
