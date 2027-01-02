// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ChatSource } from '../net/chat';
import { PromptBox } from './PromptBox';

// t-19522: a live agent's conversation its machine refused or could not give (net/live.ts asks again every 2 s by itself) said
// "Nothing said yet." to a viewer for as long as the failure lasted. Now it says that it could not be read; a first answer that is only
// late says it is being read, after the shell's usual 300 ms so an ordinary open never flashes; the invitation to write stays in place.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const live: AgentTileModel = { id: 'n1/a-1', machineId: 'n1', name: 'one', accent: '#fff', machine: 'laptop', workspace: '/w', state: 'idle', preview: '', terminal: false };
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const text = () => (host.textContent ?? '').replace(/[\u2068\u2069]/g, '');
/** A source that refuses (`code`), answers empty (`'empty'`) or stays silent (`'silent'`); `give` answers later by hand. */
const sourceOf = (how: string) => {
  let on: ((lines: never[], replace: boolean) => void) | undefined;
  const source: ChatSource = { connect(lines, refused) { on = lines as never; if (how === 'empty') lines([], true); else if (how !== 'silent') refused?.(how); return { close() {} }; } };
  return { source, give: () => act(() => on?.([], true)) };
};

it('tells a viewer that a refused conversation could not be read, never "Nothing said yet"', async () => {
  act(() => root.render(<PromptBox agent={live} source={sourceOf('node.timeout').source} />));
  await flush();
  expect(text()).toContain(t('chat-ended-unread'));
  expect(text()).not.toContain(t('chat-empty-watching'));
});

it('keeps the invitation for who may write, with the failure beside it', async () => {
  act(() => root.render(<PromptBox agent={live} send={async () => true} source={sourceOf('protocol.capability_missing').source} />));
  await flush();
  expect(host.querySelector('[data-chat-empty]')).not.toBeNull();
  expect(host.querySelector('textarea')).not.toBeNull();
  expect(text()).toContain(t('chat-ended-unread'));
});

it('says nothing for an ordinary quick open, "being read" only when late, and the empty answer then as before', async () => {
  vi.useFakeTimers();
  const s = sourceOf('silent');
  act(() => root.render(<PromptBox agent={live} source={s.source} />));
  expect(text()).not.toContain(t('chat-older-loading'));
  expect(text()).not.toContain(t('chat-empty-watching'));
  act(() => { vi.advanceTimersByTime(350); });
  expect(text()).toContain(t('chat-older-loading'));
  s.give();
  expect(text()).not.toContain(t('chat-older-loading'));
  expect(text()).toContain(t('chat-empty-watching'));
});

it('an answered empty conversation still says "Nothing said yet" at once', async () => {
  act(() => root.render(<PromptBox agent={live} source={sourceOf('empty').source} />));
  await flush();
  expect(text()).toContain(t('chat-empty-watching'));
});
