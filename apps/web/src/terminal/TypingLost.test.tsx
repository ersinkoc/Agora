// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { TypingLost } from './TypingLost';
import { TypingLostWatch } from './typingWatch';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const show = (w: TypingLostWatch, asking = false, onClosed = () => {}) => {
  const gate = { state: () => w.state(), subscribe: (l: () => void) => w.subscribe(l), dismiss: () => w.dismiss() };
  act(() => root.render(<TypingLost gate={gate} asking={asking} onClosed={onClosed} />));
};

it('says one thing at a time, as a status, and goes when it is closed', () => {
  const w = new TypingLostWatch(true);
  const closed = vi.fn();
  show(w, false, closed);
  expect(host.textContent).toBe('');
  act(() => { w.link(false); w.sent(); w.unanswered(); });
  expect(host.querySelector('[role=status]')?.textContent).toBe('Not connected. What you type is not sent.');
  act(() => w.link(true));
  expect(host.querySelector('[role=status]')?.textContent).toMatch(/^What you typed last may not have reached this machine\./);
  const button = host.querySelector('button')!;
  const down = new MouseEvent('mousedown', { bubbles: true, cancelable: true });
  button.dispatchEvent(down);
  expect(down.defaultPrevented).toBe(true); // the terminal keeps the keyboard
  act(() => button.click());
  expect(host.textContent).toBe('');
  expect(closed).toHaveBeenCalledTimes(1);
});

it('leaves the place to the question for the OK, whose keys wait and are not lost', () => {
  const w = new TypingLostWatch(true);
  w.sent(); w.unanswered();
  show(w, true);
  expect(host.textContent).toBe('');
  show(w);
  expect(host.querySelector('[data-typing-lost=maybe]')).not.toBeNull();
});
