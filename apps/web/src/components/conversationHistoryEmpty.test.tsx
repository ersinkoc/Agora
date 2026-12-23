// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { TranscriptItem } from '../net/transcript';
import type { ChatLine } from '../net/chat';
import { beginningLoaded, ConversationHistory, historyEmpty, type HistoryEmpty } from './ConversationHistory';
import { isolated } from './pairChoice';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
afterEach(() => { document.body.innerHTML = ''; });

const opened = async (items: TranscriptItem[], query = '', empty: HistoryEmpty = { kind: 'none' }) => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  await act(async () => root.render(<ConversationHistory name="one" items={items} empty={empty} />));
  await act(async () => host.querySelector('button')!.click());
  if (query) {
    const input = document.querySelector<HTMLInputElement>('input[type="search"]')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, query);
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
  }
  const text = document.querySelector('[role="dialog"]')?.textContent ?? '';
  await act(async () => root.unmount());
  return text;
};
const reply = { kind: 'reply', id: 'r1', text: 'hello there', atMs: 1 } as unknown as TranscriptItem;

// F519065 (t-13705): History with no messages says nothing was said only when the chat holds the conversation from its beginning;
// otherwise that no message is loaded there yet, with how to load more only when that can be done now, or that the machine is away.
// "No match" is only for a search that found nothing among loaded messages.
it('an empty history says what is true of the conversation, with or without a search', async () => {
  for (const query of ['', 'zzz']) {
    const said = await opened([], query, { kind: 'said' });
    expect(said).toContain(t('chat-empty-watching'));
    expect(said).not.toContain(t('chat-no-match'));
    const none = await opened([], query, { kind: 'none' });
    expect(none).toContain(t('chat-browse-none-loaded'));
    expect(none).not.toContain(t('chat-browse-load-older'));
    expect(none).not.toContain(t('chat-empty-watching'));
    expect(none).not.toContain(t('chat-no-match'));
    const older = await opened([], query, { kind: 'older' });
    expect(older).toContain(`${t('chat-browse-none-loaded')} ${t('chat-browse-load-older')}`);
    const away = await opened([], query, { kind: 'away', machine: 'Laptop' });
    expect(away).toContain('Laptop');
    expect(away).toContain(t('terminal-past-away', { name: isolated('Laptop') }));
    expect(away).not.toContain(t('chat-browse-load-older'));
    expect(away).not.toContain(t('chat-empty-watching'));
  }
});

it('a search that finds nothing in a history with messages says no match', async () => {
  const text = await opened([reply], 'zzz', { kind: 'said' });
  expect(text).toContain(t('chat-no-match'));
  expect(await opened([reply])).toContain('hello there');
});

const line = (id: number, kind: ChatLine['kind'] = 'tool') => ({ id, atMs: id, text: 'x', path: '', kind, role: 'agent' }) as ChatLine;
const at = { source: true, away: false, lines: [] as ChatLine[], trimmed: 0, past: 'more' as const };

it('the beginning counts as loaded only as the chat itself would say nothing was said', () => {
  // (a) not loaded yet, or the machine away: never "nothing said".
  expect(beginningLoaded({ ...at, source: false })).toBe(false);
  expect(beginningLoaded({ ...at, away: true })).toBe(false);
  // (b) the loaded end is one long turn of tool calls with older messages not loaded: not the beginning.
  expect(beginningLoaded({ ...at, lines: [line(50), line(51)] })).toBe(false);
  expect(beginningLoaded({ ...at, lines: [line(1), line(2)], trimmed: 3 })).toBe(false);
  // The beginning: no line at all, the first line starts the conversation, or nothing older is there.
  expect(beginningLoaded(at)).toBe(true);
  expect(beginningLoaded({ ...at, lines: [line(1), line(2)] })).toBe(true);
  expect(beginningLoaded({ ...at, lines: [line(50)], past: 'none' })).toBe(true);
});

it('how to load more is said only when older messages can be loaded now', () => {
  const tools = { ...at, lines: [line(50), line(51)], machine: 'Laptop', older: true };
  expect(historyEmpty({ ...tools, away: true })).toEqual({ kind: 'away', machine: 'Laptop' });
  expect(historyEmpty({ ...tools, source: false })).toEqual({ kind: 'none' });
  expect(historyEmpty({ ...tools, older: false })).toEqual({ kind: 'none' });
  expect(historyEmpty(tools)).toEqual({ kind: 'older' });
  expect(historyEmpty({ ...tools, past: 'failed' })).toEqual({ kind: 'older' });
  expect(historyEmpty({ ...at, machine: 'Laptop', older: true })).toEqual({ kind: 'said' });
});

it.each(['away', 'none', 'older', 'said'] as const)('loads the first messages in an empty History (%s), then holds them in place', async kind => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const show = (items: TranscriptItem[], empty: HistoryEmpty) =>
    act(async () => root.render(<ConversationHistory name="one" items={items} empty={empty} />));
  const text = () => document.querySelector('[role="dialog"]')?.textContent ?? '';
  try {
    await show([], kind === 'away' ? { kind, machine: 'Harbor' } : { kind });
    await act(async () => host.querySelector('button')!.click());
    if (kind === 'away') {
      expect(text()).toContain('Harbor');
      await show([], { kind: 'none' });
      expect(text()).toContain(t('chat-browse-none-loaded'));
      expect(text()).not.toContain('Harbor');
    }
    await show([reply], { kind: 'none' });
    expect(text()).toContain('hello there');
    await show([reply, { kind: 'reply', id: 'r2', text: 'another answer', atMs: 2 }], { kind: 'none' });
    expect(text()).toContain('hello there');
    expect(text()).not.toContain('another answer');
  } finally {
    await act(async () => root.unmount());
  }
});
