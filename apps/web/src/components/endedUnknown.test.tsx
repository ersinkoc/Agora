// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { ChatLine, ChatSource } from '../net/chat';
import { ASK_CONVERSATION_MS, EndedUnknown } from './EndedUnknown';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); vi.useFakeTimers(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const entry = { id: 1, role: 'agent', text: 'kept words' } as unknown as ChatLine;
// A chat source that answers with `lines` once `answer` is called (never, when it is not).
const chatOf = (lines: ChatLine[]) => {
  let on: ((l: ChatLine[], replace: boolean) => void) | undefined;
  const close = vi.fn();
  const source: ChatSource = { connect(fn) { on = fn; return { close }; } };
  return { source, close, answer: () => act(() => on?.(lines, true)) };
};
const terminal = { connect: () => ({ sendInput: vi.fn(), resize: vi.fn(), close: vi.fn() }) };
const draw = (chat: ChatSource | undefined, away?: string) =>
  act(() => root.render(<EndedUnknown chat={chat} terminal={terminal} away={away} renderChat={() => <p data-chat="">the conversation</p>} />));

describe('an ended agent the window cannot tell (t-13780, agent-305)', () => {
  it('shows its conversation when its machine kept one, never an invitation to write', () => {
    const c = chatOf([entry]);
    draw(c.source);
    c.answer();
    expect(host.querySelector('[data-chat]')).not.toBeNull();
    expect(host.textContent).not.toContain('Tell it what to do');
    expect(c.close).toHaveBeenCalled();
  });

  it('shows the terminal history when there is no conversation, or no answer within the limit', () => {
    const empty = chatOf([]);
    draw(empty.source);
    empty.answer();
    expect(host.querySelector('[data-terminal-history]')).not.toBeNull();
    act(() => root.unmount());
    root = createRoot(host);
    const silent = chatOf([entry]);
    draw(silent.source);
    act(() => { vi.advanceTimersByTime(ASK_CONVERSATION_MS + 10); });
    expect(host.querySelector('[data-terminal-history]')).not.toBeNull();
    expect(host.querySelector('[data-chat]')).toBeNull();
  });

  it('asks nothing while the machine is away, says so, and asks once it is back', () => {
    const c = chatOf([entry]);
    const connect = vi.spyOn(c.source, 'connect');
    draw(c.source, 'laptop');
    expect(connect).not.toHaveBeenCalled();
    expect(host.textContent?.replace(/[\u2068\u2069]/g, '')).toContain('Shown when laptop is back.');
    draw(c.source);
    expect(connect).toHaveBeenCalledOnce();
    c.answer();
    expect(host.querySelector('[data-chat]')).not.toBeNull();
  });

  it('decides once: content shown does not jump to the other view on a later draw', () => {
    const c = chatOf([entry]);
    draw(c.source);
    c.answer();
    expect(host.querySelector('[data-chat]')).not.toBeNull();
    draw(chatOf([]).source); // e.g. the list of kinds arrived and the page drew again
    expect(host.querySelector('[data-chat]')).not.toBeNull();
    expect(host.querySelector('[data-terminal-history]')).toBeNull();
  });
});

describe('entries that come after the limit (agent-305)', () => {
  it('replace the history with the conversation; an empty answer changes nothing', () => {
    let on: ((l: ChatLine[], replace: boolean) => void) | undefined;
    const close = vi.fn();
    draw({ connect(fn) { on = fn; return { close }; } });
    act(() => { vi.advanceTimersByTime(ASK_CONVERSATION_MS + 10); });
    expect(host.querySelector('[data-terminal-history]')).not.toBeNull();
    expect(close).not.toHaveBeenCalled(); // still asking
    act(() => on?.([], true));
    expect(host.querySelector('[data-terminal-history]')).not.toBeNull();
    act(() => on?.([entry], false));
    expect(host.querySelector('[data-chat]')).not.toBeNull();
    expect(close).toHaveBeenCalledOnce();
  });
});
