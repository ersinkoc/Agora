// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import { PromptBox } from './PromptBox';
import { CommandError } from '../net/live';

// ADR-0089 decision 4 (M3.3): the conversation reads older pages from the node's transcript when the reader asks, above what the live
// snapshot held, until the node says nothing older remains.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent: AgentTileModel = { id: 'n1/a-1', machineId: 'n1', name: 'one', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false };
const line = (id: number): ChatLine => ({ id, atMs: id, role: 'agent', kind: 'text', text: `entry ${id}`, path: '' });
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const older = () => host.querySelector<HTMLButtonElement>('button[data-older]');

describe('older pages of a conversation', () => {
  // t-17828: a phone's link breaks and comes back many times a day, and each time the machine sends its newest entries again.
  const reconnecting = (first: ChatLine[], pages: Record<number, { lines: ChatLine[]; more: boolean } | Promise<{ lines: ChatLine[]; more: boolean }>>) => {
    let on: ((lines: ChatLine[], replace: boolean) => void) | undefined;
    const asked: number[] = [];
    const source: ChatSource = {
      connect(onLines) { on = onLines; onLines(first, true); return { close() {} }; },
      older(beforeId) { asked.push(beforeId); return Promise.resolve(pages[beforeId] ?? { lines: [], more: false }); },
    };
    return { source, asked, again: (lines: ChatLine[]) => act(() => on?.(lines, true)) };
  };
  const draw = async (source: ChatSource) => { act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />)); await flush(); };
  const press = async () => { await act(async () => { older()?.click(); }); await flush(); };

  it('keeps the pages the person loaded when the link comes back and the new snapshot joins them', async () => {
    const r = reconnecting([line(21), line(22)], { 21: { lines: [line(19), line(20)], more: false } });
    await draw(r.source);
    await press();
    r.again([line(22), line(23)]);
    for (const id of [19, 20, 21, 22, 23]) expect(host.textContent?.split(`entry ${id}`)).toHaveLength(2);
    // Still from its beginning: nothing older is offered.
    expect(older()).toBeNull();
  });

  it('offers the older pages again when the new snapshot starts later than what was held', async () => {
    const r = reconnecting([line(21), line(22)], { 21: { lines: [line(20)], more: false }, 40: { lines: [line(39)], more: true } });
    await draw(r.source);
    await press();
    expect(older()).toBeNull();
    r.again([line(40), line(41)]);
    // No hole: what does not join goes, and the way back to it is there.
    expect(host.textContent).not.toContain('entry 22');
    expect(older()?.textContent).toBe('Load earlier messages');
    await press();
    expect(r.asked).toEqual([21, 40]);
    expect(host.textContent).toContain('entry 39');
  });

  it('leaves out a page that answers after a later snapshot, and offers it again', async () => {
    let answer: (page: { lines: ChatLine[]; more: boolean }) => void = () => {};
    const r = reconnecting([line(21)], { 21: new Promise((done) => { answer = done; }) });
    await draw(r.source);
    await press();
    r.again([line(40)]);
    await act(async () => { answer({ lines: [line(20)], more: false }); });
    await flush();
    expect(host.textContent).not.toContain('entry 20');
    expect(older()?.textContent).toBe('Load earlier messages');
  });

  it('negative control: a snapshot whose ids began again keeps nothing of the conversation before', async () => {
    const r = reconnecting([line(21), line(22)], { 21: { lines: [line(20)], more: false } });
    await draw(r.source);
    await press();
    r.again([{ ...line(21), atMs: 9000, text: 'another one' }]);
    expect(host.textContent).toContain('another one');
    expect(host.textContent).not.toContain('entry 20');
  });

  it('loads the page before the oldest entry held, then the next, and stops when the node says nothing remains', async () => {
    const asked: number[] = [];
    const source: ChatSource = {
      connect(on) { on([line(21), line(22)], true); return { close() {} }; },
      older(beforeId) {
        asked.push(beforeId);
        return Promise.resolve(beforeId === 21
          ? { lines: [line(19), line(20)], more: true }
          : { lines: [line(18)], more: false });
      },
    };
    act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />));
    await flush();
    expect(older()?.textContent).toBe('Load earlier messages');
    expect(host.textContent).not.toContain('entry 20');
    await act(async () => { older()?.click(); });
    await flush();
    expect(asked).toEqual([21]);
    const text = host.textContent ?? '';
    expect(text.indexOf('entry 19')).toBeGreaterThan(-1);
    expect(text.indexOf('entry 19')).toBeLessThan(text.indexOf('entry 21'));
    await act(async () => { older()?.click(); });
    await flush();
    expect(asked).toEqual([21, 19]);
    expect(host.textContent).toContain('entry 18');
    // Nothing older remains: no button.
    expect(older()).toBeNull();
  });

  it('a conversation that starts at its first entry offers nothing older (t-650, agent-160)', async () => {
    let asked = 0;
    const source: ChatSource = {
      connect(on) { on([line(1), line(2), line(3)], true); return { close() {} }; },
      older: () => { asked++; return Promise.resolve({ lines: [], more: false }); },
    };
    act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />));
    await flush();
    expect(older()).toBeNull();
    expect(asked).toBe(0);
  });

  it("a terminal agent's conversation that starts at its session file's start offers nothing older (ADR-0168, 2026-12-11)", async () => {
    let asked = 0;
    const start = 2 ** 40;
    const source: ChatSource = {
      connect(on) { on([line(start), line(start + 120), line(start + 300)], true); return { close() {} }; },
      older: () => { asked++; return Promise.resolve({ lines: [], more: false }); },
    };
    act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />));
    await flush();
    expect(host.textContent).toContain(`entry ${start}`);
    expect(older()).toBeNull();
    expect(asked).toBe(0);
  });

  it('negative control: a terminal agent whose oldest entry held is past the file\'s start still offers older pages', async () => {
    const start = 2 ** 40;
    const source: ChatSource = {
      connect(on) { on([line(start + 120), line(start + 300)], true); return { close() {} }; },
      older: () => Promise.resolve({ lines: [], more: false }),
    };
    act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />));
    await flush();
    expect(older()?.textContent).toBe('Load earlier messages');
  });

  it('an empty older page hides the button (a fresh start whose ids run on from an earlier session)', async () => {
    const source: ChatSource = {
      connect(on) { on([line(40)], true); return { close() {} }; },
      older: () => Promise.resolve({ lines: [], more: false }),
    };
    act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />));
    await flush();
    await act(async () => { older()?.click(); });
    await flush();
    expect(older()).toBeNull();
  });

  it('negative control: a source that cannot ask for older pages shows no button', async () => {
    const source: ChatSource = { connect(on) { on([line(7)], true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />));
    await flush();
    expect(older()).toBeNull();
  });

  it('says when a page could not be read, and tries again', async () => {
    let fail = true;
    const source: ChatSource = {
      connect(on) { on([line(5)], true); return { close() {} }; },
      older: () => (fail ? Promise.reject(new Error('node.offline')) : Promise.resolve({ lines: [line(4)], more: false })),
    };
    act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />));
    await flush();
    await act(async () => { older()?.click(); });
    await flush();
    expect(older()?.textContent).toBe('Could not load earlier messages. Try again');
    fail = false;
    await act(async () => { older()?.click(); });
    await flush();
    expect(host.textContent).toContain('entry 4');
    expect(older()).toBeNull();
  });
});

it('opens only the latest fresh-start notice and keeps archive pages separate from the live draft', async () => {
  const marker = (id: number): ChatLine => ({ ...line(id), kind: 'notice', code: 'agent.started_again' });
  const calls: [number, number][] = [];
  const version = new Uint8Array(32).fill(7);
  const source: ChatSource = {
    connect(on) { on([marker(19), marker(20), line(21)], true); return { close() {} }; },
    async earlier(before, opaque) {
      calls.push([before, opaque.length]);
      if (before) throw new CommandError('chat.history_changed');
      return { lines: [line(18)], more: true, archiveVersion: version };
    },
  };
  act(() => root.render(<PromptBox agent={agent} source={source} />));
  await flush();
  const buttons = () => [...host.querySelectorAll('button')].filter(button => button.textContent === 'Earlier saved session');
  expect(buttons()).toHaveLength(0);
  act(() => root.render(<PromptBox agent={{ ...agent, chatEarlierHistory: true }} source={source} send={async () => true} />));
  await flush();
  expect(buttons()).toHaveLength(1);
  await act(async () => buttons()[0]?.click());
  const dialog = () => document.querySelector('[role=dialog]');
  expect(dialog()?.textContent).toContain('entry 18');
  expect(dialog()?.querySelector('textarea')).toBeNull();
  expect(host.textContent).not.toContain('entry 18');
  const more = [...(dialog()?.querySelectorAll('button') ?? [])].find(button => button.textContent === 'Load earlier messages');
  await act(async () => more?.click());
  expect(calls).toEqual([[0, 0], [18, 32]]);
  expect(dialog()?.textContent).toContain('The saved session changed');
  expect(dialog()?.textContent).not.toContain('entry 18');
});

it('drops stale loadOlder lines when the chat source changes mid-request', async () => {
  let resolveOlderA!: (v: { lines: ChatLine[]; more: boolean }) => void;
  const srcA: ChatSource = {
    connect(on) { on([line(20)], true); return { close() {} }; },
    older: () => new Promise(r => { resolveOlderA = r; }),
  };
  const srcB: ChatSource = {
    connect(on) { on([line(30)], true); return { close() {} }; },
    older: async () => ({ lines: [], more: false }),
  };
  act(() => root.render(<PromptBox agent={agent} source={srcA} send={async () => true} />));
  await flush();
  await act(async () => { older()?.click(); });

  act(() => root.render(<PromptBox agent={{ ...agent, id: 'm1/a-2' }} source={srcB} send={async () => true} />));
  await flush();
  await act(async () => {
    resolveOlderA({ lines: [{ ...line(10), text: 'SECRET-FROM-A' }], more: false });
  });
  await flush();
  expect(host.textContent).not.toContain('SECRET-FROM-A');
  expect(host.textContent).toContain('entry 30');
});
