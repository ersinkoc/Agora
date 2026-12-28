// @vitest-environment jsdom
// t-11614 slice 4 (docs/ux/agent-chat.md): the plan strip above the composer (F10) and an empty conversation's title and commands (F12).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import { PlanStrip, planStrip } from './ChatEntry';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

type Step = NonNullable<ChatLine['steps']>[number];
const plan = (id: number, steps: [string, Step['status']][]): ChatLine =>
  ({ id, atMs: 0, role: 'agent', kind: 'plan', text: steps.map(([s]) => s).join('\n'), path: '', steps: steps.map(([text, status]) => ({ text, status }) as Step) });
const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'fake · mint', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false, ...over });
const fixed = (lines: ChatLine[]): ChatSource => ({ connect(on) { on(lines, true); return { close() {} }; } });

describe('the plan strip (F10)', () => {
  it('says the latest plan\'s progress and the step in hand while steps are left, and nothing once all are done', () => {
    expect(planStrip([plan(1, [['read the code', 'completed'], ['fix the bug', 'in_progress']])])).toEqual({ done: 1, total: 2, step: 'fix the bug' });
    // The latest plan counts, not an earlier copy.
    expect(planStrip([plan(1, [['a', 'pending']]), plan(2, [['a', 'completed'], ['b', 'completed']])])).toBeUndefined();
    // An older node's plan has no status: nothing to count, no strip.
    expect(planStrip([{ ...plan(1, [['a', 'pending']]), steps: undefined }])).toBeUndefined();
    expect(planStrip([])).toBeUndefined();
  });

  it('draws one quiet line, goes a minute after the turn ended, and is not drawn for a turn already over', () => {
    vi.useFakeTimers();
    const lines = [plan(1, [['read the code', 'completed'], ['fix the bug', 'in_progress']])];
    const go = vi.fn();
    act(() => root.render(<PlanStrip lines={lines} turnOver={false} onGo={go} />));
    const strip = host.querySelector<HTMLButtonElement>('[data-plan-strip]');
    expect(strip?.textContent).toBe('Show the plan: fix the bug, 1 of 2 done');
    expect([...strip!.querySelectorAll('[data-plan-bars] > span')]).toHaveLength(2);
    // Its name says what pressing it does (agent-272's N1).
    expect(strip?.hasAttribute('aria-label')).toBe(false);
    act(() => strip?.click());
    expect(go).toHaveBeenCalledOnce();
    act(() => root.render(<PlanStrip lines={lines} turnOver onGo={go} />));
    act(() => { vi.advanceTimersByTime(59_000); });
    expect(host.querySelector('[data-plan-strip]')).not.toBeNull();
    act(() => { vi.advanceTimersByTime(1_000); });
    expect(host.querySelector('[data-plan-strip]')).toBeNull();
    act(() => root.unmount());
    root = createRoot(host);
    act(() => root.render(<PlanStrip lines={lines} turnOver onGo={go} />));
    expect(host.querySelector('[data-plan-strip]')).toBeNull();
  });
});

describe('the plan strip beside its card (agent-272\'s N2)', () => {
  it('steps aside while the plan\'s own card is whole on screen, and comes back once it scrolls away', () => {
    let seen: ((entries: { isIntersecting: boolean; intersectionRatio: number }[]) => void) | undefined;
    const watched: Element[] = [];
    const real = (globalThis as { IntersectionObserver?: unknown }).IntersectionObserver;
    (globalThis as { IntersectionObserver?: unknown }).IntersectionObserver = class {
      constructor(on: typeof seen) { seen = on; }
      observe(el: Element) { watched.push(el); }
      disconnect() {}
    };
    try {
      const log = { current: document.createElement('div') };
      const card = document.createElement('div');
      card.setAttribute('data-plan', '');
      log.current.append(document.createElement('div'), card);
      const lines = [plan(1, [['read the code', 'completed'], ['fix the bug', 'in_progress']])];
      act(() => root.render(<PlanStrip lines={lines} turnOver={false} onGo={() => {}} log={log} />));
      expect(watched.at(-1)).toBe(card);
      expect(host.querySelector('[data-plan-strip]')).not.toBeNull();
      act(() => seen?.([{ isIntersecting: true, intersectionRatio: 1 }]));
      expect(host.querySelector('[data-plan-strip]')).toBeNull();
      // Half the card is not the whole of it.
      act(() => seen?.([{ isIntersecting: true, intersectionRatio: 0.5 }]));
      expect(host.querySelector('[data-plan-strip]')).not.toBeNull();
      act(() => seen?.([{ isIntersecting: false, intersectionRatio: 0 }]));
      expect(host.querySelector('[data-plan-strip]')).not.toBeNull();
    } finally {
      (globalThis as { IntersectionObserver?: unknown }).IntersectionObserver = real;
    }
  });
});

describe('an empty conversation (F12)', () => {
  const commands = [{ name: 'review', description: 'Review the change', inputHint: '' }, { name: 'test', description: '', inputHint: '' }, { name: 'init', description: '', inputHint: '' }, { name: 'help', description: '', inputHint: '' }];

  it('says who to tell and offers up to three of the agent\'s own commands, which go in the box and nothing is sent', () => {
    const send = vi.fn();
    act(() => root.render(<PromptBox agent={agent({ session: { modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 0, contextWindow: 0, commands } })} source={fixed([])} send={send} />));
    const empty = host.querySelector('[data-chat-empty]') as HTMLElement;
    expect(empty.textContent).toContain('Tell fake · mint what to do');
    const chips = [...empty.querySelectorAll<HTMLButtonElement>('[data-chat-empty-commands] button')];
    expect(chips.map((c) => c.textContent)).toEqual(['/review', '/test', '/init']);
    act(() => chips[0]?.click());
    const box = host.querySelector('textarea') as HTMLTextAreaElement;
    expect(box.value).toBe('/review ');
    expect(document.activeElement).toBe(box);
    expect(send).not.toHaveBeenCalled();
  });

  it('has the title alone when the agent offers no command, and keeps the old line for a watcher', () => {
    act(() => root.render(<PromptBox agent={agent()} source={fixed([])} send={vi.fn()} />));
    expect(host.querySelector('[data-chat-empty] p')?.textContent).toBe('Tell fake · mint what to do');
    expect(host.querySelector('[data-chat-empty-commands]')).toBeNull();
    act(() => root.render(<PromptBox agent={agent()} source={fixed([])} />));
    expect(host.querySelector('[data-chat-empty]')).toBeNull();
    expect(host.textContent).toContain('Nothing said yet.');
  });
});
