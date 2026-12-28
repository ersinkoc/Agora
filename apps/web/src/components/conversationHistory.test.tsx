// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it } from 'vitest';
import { PromptBox } from './PromptBox';
import type { ChatLine, ChatSource } from '../net/chat';
import { setLanguage } from '../i18n';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it('browses a stable terminal transcript as replies arrive and keeps the editor draft', async () => {
  setLanguage('en');
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const line = (id: number, text: string): ChatLine => ({ id, text, atMs: id, path: '', kind: 'text', role: id === 1 ? 'user' : 'agent' });
  let publish: Parameters<ChatSource['connect']>[0] = () => {};
  const source: ChatSource = { connect(fn) { publish = fn; fn([line(1, 'question'), line(2, 'answer')], true); return { close() {} }; } };
  const button = (label: string) => document.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`)!;
  const dialog = () => document.querySelector('[role=dialog]')?.textContent;
  try {
    const box = <PromptBox source={source} send={async () => true} agent={{
      id: 'm/a', name: 'one', accent: 'var(--accent)', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: true,
    }} />;
    await act(async () => root.render(box));
    const field = host.querySelector('textarea')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(field, 'draft');
      field.dispatchEvent(new Event('input', { bubbles: true }));
      button('Add to the message').click();
    });
    act(() => [...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find((r) => r.textContent === 'Large editor')?.click());
    expect(field.rows).toBe(12);
    await act(async () => button('History').click());
    expect(dialog()).toContain('answer');
    act(() => publish([line(3, 'extra')], false));
    expect(dialog()).not.toContain('extra');
    act(() => button('Previous message').click());
    expect(dialog()).toContain('question');
    const search = document.querySelector('input[type=search]')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(search, 'ANS');
      search.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(dialog()).toContain('answer');
    expect(dialog()).toContain('1 / 1');
    expect(field.value).toBe('draft');
    act(() => root.render(null));
    await act(async () => root.render(box));
    expect(host.querySelector('textarea')?.value).toBe('draft');
  } finally { act(() => root.unmount()); host.remove(); }
});
