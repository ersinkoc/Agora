// @vitest-environment jsdom
// t-16198: search in a conversation, in its place: the head's button, the count, the steps between matches, older messages by press only.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AgentTileModel } from '../model';
import type { ChatLine, ChatSource } from '../net/chat';
import { searchAsk } from '../net/historyAsk';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
let root: Root;
beforeEach(() => { vi.useFakeTimers(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const agent = { id: 'n/a', name: 'a', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false } as unknown as AgentTileModel;
const user = (id: number, text: string): ChatLine => ({ id, atMs: id, role: 'user', kind: 'text', text, path: '' });
const reply = (id: number, text: string): ChatLine => ({ id, atMs: id, role: 'agent', kind: 'text', text, path: '' });
let push: (l: ChatLine[]) => void;
const draw = (lines: ChatLine[], older?: ChatSource['older']) => {
  const source: ChatSource = { connect(on) { push = (l) => on(l, false); on(lines, true); return { close() {} }; }, ...(older ? { older } : {}) };
  act(() => root.render(<PromptBox agent={agent} source={source} send={async () => true} />));
};
const $ = <T extends HTMLElement>(s: string) => host.querySelector<T>(s);
const open = () => act(() => $('[data-chat-search-open]')?.click());
const type = (v: string) => { act(() => {
  const i = $<HTMLInputElement>('[data-chat-search] input') as HTMLInputElement;
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(i, v);
  i.dispatchEvent(new Event('input', { bubbles: true }));
}); act(() => vi.advanceTimersByTime(300)); };
const key = (k: string, shiftKey = false) => act(() => { $('[data-chat-search] input')?.dispatchEvent(new KeyboardEvent('keydown', { key: k, shiftKey, bubbles: true, cancelable: true })); });
const count = () => $('[data-chat-search-count]')?.textContent;
const found = () => $('[data-found]')?.dataset.line;

describe('search in a conversation', () => {
  it('counts matching messages, goes to the next and the one before round both ends, and Escape puts everything back', () => {
    draw([user(1, 'a coupon'), reply(2, 'the **cou**pon'), user(3, 'else'), reply(4, 'COUPON')]);
    open();
    expect(document.activeElement).toBe($('[data-chat-search] input'));
    type('coupon');
    expect(count()).toBe('3 / 3');
    // jsdom marks no ranges, as an old browser does: the message has a frame instead.
    expect(found()).toBe('4');
    key('Enter');
    expect([count(), found()]).toEqual(['1 / 3', '1']);
    key('Enter', true);
    key('Enter', true);
    expect([count(), found()]).toEqual(['2 / 3', '2']);
    key('Escape');
    expect($('[data-chat-search]')).toBeNull();
    expect(found()).toBeUndefined();
    expect(document.activeElement).toBe($('[data-chat-search-open]'));
  });

  it('keeps the match the reader is on when messages arrive', () => {
    draw([user(1, 'coupon'), reply(2, 'coupon')]);
    open(); type('coupon'); key('Enter');
    act(() => push([user(5, 'coupon')]));
    act(() => vi.advanceTimersByTime(300));
    expect([count(), found()]).toEqual(['1 / 3', '1']);
  });

  it('draws a held message that is not drawn when the reader goes to it, and not before', async () => {
    draw(Array.from({ length: 400 }, (_, i) => user(i + 1, i === 0 ? 'the cobweb' : `line ${i}`)));
    expect($('[data-line="1"]')).toBeNull();
    open(); type('zzz');
    expect(count()).toBe('No matching messages');
    expect($('[data-line="1"]')).toBeNull();
    type('cobweb');
    await act(async () => { await vi.advanceTimersByTimeAsync(300); }); // its mark follows once it is drawn
    expect([count(), found()]).toEqual(['1 / 1', '1']);
  });

  it('reads older messages only when asked, one page a press', async () => {
    const older = vi.fn(async () => ({ lines: [user(1, 'the cobweb')], more: false }));
    draw([user(50, 'now')], older as unknown as ChatSource['older']);
    await act(async () => { await vi.advanceTimersByTimeAsync(10); });
    const before = older.mock.calls.length;
    open();
    expect($('[data-chat-search-older]')).toBeNull(); // nothing is searched yet
    type('cobweb');
    expect(older.mock.calls.length).toBe(before);
    await act(async () => { $('[data-chat-search-older]')?.click(); await vi.advanceTimersByTimeAsync(10); });
    expect(older.mock.calls.length).toBe(before + 1);
    expect(count()).toBe('1 / 1');
  });

  it('without the bar, opens when the menu of that agent asks, and closing leaves the keyboard in the conversation', () => {
    const source: ChatSource = { connect(on) { on([user(1, 'coupon')], true); return { close() {} }; } };
    act(() => root.render(<PromptBox agent={agent} source={source} bar={false} send={async () => true} />));
    expect($('[data-chat-search-open]')).toBeNull();
    act(() => searchAsk.ask('n/other'));
    expect($('[data-chat-search]')).toBeNull();
    act(() => searchAsk.ask('n/a'));
    expect($('[data-chat-search]')).not.toBeNull();
    expect(searchAsk.get()).toBeUndefined();
    key('Escape');
    expect(document.activeElement).toBe($('[role=log]'));
  });

  it('is not offered in an empty conversation', () => {
    draw([]);
    expect($('[data-chat-search-open]')).toBeNull();
  });
});
