// @vitest-environment jsdom
// F519067 (t-13898), through the whole PromptBox: two prompts the node dropped keep their words in their notices; "Send again" on each
// puts the words in the composer after the draft, the second after the first, each after an empty line, and sends nothing itself.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { QUEUE_DROPPED, type ChatLine, type ChatSource } from '../net/chat';
import { PromptBox } from './PromptBox';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const agent: AgentTileModel = { id: 'n/a', name: 'a', accent: '#fff', machine: 'm', workspace: '/w', state: 'idle', preview: '', terminal: false };
const dropped = (id: number, entry: number, text: string): ChatLine =>
  ({ id, atMs: id, role: 'agent', kind: 'notice', text, path: '', code: QUEUE_DROPPED, params: { count: '1', entries: String(entry) } });
const lines: ChatLine[] = [
  { id: 1, atMs: 1, role: 'user', kind: 'text', text: 'start', path: '' },
  dropped(5, 2, 'first words'),
  dropped(6, 3, 'second words'),
];
const source: ChatSource = { connect(on) { on(lines, true); return { close() {} }; } };

it('puts both dropped prompts back after the draft, in order, and sends nothing', async () => {
  const send = vi.fn(async () => true);
  await act(async () => { root.render(<PromptBox agent={agent} send={send} source={source} />); });
  const box = host.querySelector('textarea') as HTMLTextAreaElement;
  act(() => { Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(box, 'my draft'); box.dispatchEvent(new Event('input', { bubbles: true })); });
  const again = [...host.querySelectorAll<HTMLButtonElement>('[data-send-again]')];
  expect(again).toHaveLength(2);
  act(() => again[0]!.click());
  act(() => again[1]!.click());
  expect(box.value).toBe('my draft\n\nfirst words\n\nsecond words');
  expect(send).not.toHaveBeenCalled();
});

it('gives no Send again where nothing can be sent (a viewer)', async () => {
  await act(async () => { root.render(<PromptBox agent={agent} source={source} />); });
  expect(host.querySelector('[data-send-again]')).toBeNull();
  expect(host.textContent).toContain('first words');
});
