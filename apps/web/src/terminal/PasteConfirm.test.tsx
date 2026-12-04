// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { ATTENTION_DWELL_MS } from '../net/attention';
import { PasteConfirm } from './PasteConfirm';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
let focused: boolean;
let visibility: DocumentVisibilityState;
beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  focused = true;
  visibility = 'visible';
  vi.spyOn(document, 'hasFocus').mockImplementation(() => focused);
  vi.spyOn(document, 'visibilityState', 'get').mockImplementation(() => visibility);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

const paste = () => document.querySelector<HTMLButtonElement>('[data-terminal-paste-accept]')!;
const cancel = () => document.querySelector<HTMLButtonElement>('[data-terminal-paste-cancel]')!;
const wait = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const show = async (lines = 2, key = 'first') => {
  const onPaste = vi.fn();
  const onCancel = vi.fn();
  const onClose = vi.fn();
  act(() => root.render(<PasteConfirm key={key} lines={lines} onPaste={onPaste} onCancel={onCancel} onClose={onClose} />));
  await wait(0);
  return { onPaste, onCancel, onClose };
};

it('explains the line count and risk with Cancel first and focused', async () => {
  const callbacks = await show(3);
  const dialog = document.querySelector('[data-terminal-paste-confirm]')!;
  expect(dialog.textContent).toContain(t('terminal-paste-title', { lines: 3 }));
  expect(dialog.textContent).toContain(t('terminal-paste-body'));
  expect(dialog.querySelectorAll('button')[0]).toBe(cancel());
  expect(document.activeElement).toBe(cancel());
  expect(paste().disabled).toBe(true);
  expect(callbacks.onPaste).not.toHaveBeenCalled();
  expect(callbacks.onCancel).not.toHaveBeenCalled();
});

it('requires the complete fresh dwell before Paste and takes one answer only', async () => {
  const callbacks = await show();
  act(() => paste().click());
  await wait(ATTENTION_DWELL_MS - 1);
  expect(paste().disabled).toBe(true);
  act(() => paste().click());
  expect(callbacks.onPaste).not.toHaveBeenCalled();
  await wait(1);
  expect(paste().disabled).toBe(false);
  act(() => { paste().click(); paste().click(); cancel().click(); });
  expect(callbacks.onPaste).toHaveBeenCalledTimes(1);
  expect(callbacks.onCancel).not.toHaveBeenCalled();
});

it('Cancel needs no dwell and can never send the pending paste', async () => {
  const callbacks = await show();
  act(() => { cancel().click(); cancel().click(); });
  await wait(ATTENTION_DWELL_MS);
  act(() => paste().click());
  expect(callbacks.onCancel).toHaveBeenCalledTimes(1);
  expect(callbacks.onPaste).not.toHaveBeenCalled();
});

it.each(['escape', 'outside'])('%s cancels once without pasting', async (how) => {
  const callbacks = await show();
  act(() => {
    if (how === 'escape') document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    else {
      // Radix defers a primary outside pointer until its completed click.
      document.body.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0 }));
      document.body.dispatchEvent(new MouseEvent('click', { bubbles: true, button: 0 }));
    }
  });
  expect(callbacks.onCancel).toHaveBeenCalledTimes(1);
  expect(callbacks.onPaste).not.toHaveBeenCalled();
});

it('focus resets Paste immediately, including another click in the same event batch', async () => {
  const callbacks = await show();
  await wait(ATTENTION_DWELL_MS);
  const accept = paste();
  act(() => {
    window.dispatchEvent(new Event('focus'));
    accept.dispatchEvent(new MouseEvent('click', { bubbles: true }));
  });
  expect(callbacks.onPaste).not.toHaveBeenCalled();
  expect(paste().disabled).toBe(true);
  await wait(ATTENTION_DWELL_MS - 1);
  expect(paste().disabled).toBe(true);
  await wait(1);
  act(() => paste().click());
  expect(callbacks.onPaste).toHaveBeenCalledTimes(1);
});

it('a hidden or blurred window cannot earn readiness; returning starts a whole dwell', async () => {
  const callbacks = await show();
  await wait(ATTENTION_DWELL_MS);
  focused = false;
  visibility = 'hidden';
  act(() => { window.dispatchEvent(new Event('blur')); document.dispatchEvent(new Event('visibilitychange')); });
  expect(paste().disabled).toBe(true);
  await wait(10 * ATTENTION_DWELL_MS);
  expect(paste().disabled).toBe(true);
  focused = true;
  visibility = 'visible';
  act(() => { document.dispatchEvent(new Event('visibilitychange')); window.dispatchEvent(new Event('focus')); });
  act(() => paste().click());
  expect(callbacks.onPaste).not.toHaveBeenCalled();
  await wait(ATTENTION_DWELL_MS);
  act(() => paste().click());
  expect(callbacks.onPaste).toHaveBeenCalledTimes(1);
});

it('a keyed replacement cannot inherit the previous request readiness', async () => {
  const first = await show();
  await wait(ATTENTION_DWELL_MS);
  const second = await show(5, 'second');
  expect(paste().disabled).toBe(true);
  act(() => paste().click());
  expect(first.onPaste).not.toHaveBeenCalled();
  expect(first.onCancel).not.toHaveBeenCalled();
  expect(second.onPaste).not.toHaveBeenCalled();
  await wait(ATTENTION_DWELL_MS);
  act(() => paste().click());
  expect(second.onPaste).toHaveBeenCalledTimes(1);
});

it('hands focus back to its terminal owner after the dialog unmounts', async () => {
  const callbacks = await show();
  expect(callbacks.onClose).not.toHaveBeenCalled();
  act(() => root.render(null));
  await wait(0);
  expect(callbacks.onClose).toHaveBeenCalledTimes(1);
  expect(callbacks.onPaste).not.toHaveBeenCalled();
  expect(callbacks.onCancel).not.toHaveBeenCalled();
});
