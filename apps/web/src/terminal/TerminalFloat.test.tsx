// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';
import { TerminalFloat } from './TerminalFloat';
import { readStyles } from '../design/readStyles';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | undefined;
let host: HTMLDivElement | undefined;
afterEach(() => { act(() => root?.unmount()); host?.remove(); root = undefined; host = undefined; });

const show = (offer: string, onCopy = vi.fn(), onIgnore = vi.fn(), onShare?: () => void) => {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() => root?.render(<TerminalFloat atBottom onJump={() => {}} offer={offer} onCopy={onCopy} onShare={onShare} onIgnore={onIgnore} />));
  const button = (name: string) => [...host!.querySelectorAll('button')].find((b) => b.textContent === name);
  return { el: host, onCopy, onIgnore, button };
};

// #1263: a whole agent reply of many lines is offered.
it('shows a multi-line offer whole, with its line count and what a pasted line does, and copies only on Copy', () => {
  const reply = Array.from({ length: 300 }, (_, i) => `line ${i + 1} of the reply`).join('\n');
  const { el, onCopy, onIgnore, button } = show(reply);
  expect(el.querySelector('pre')?.textContent).toBe(reply);
  expect(el.querySelector('pre')?.className).toContain('terminal-offer__preview--lines');
  expect(el.textContent).not.toContain('It ends with a line break');
  expect(el.textContent).toContain('(300 lines, ');
  expect(el.textContent).toContain('It has 300 lines. Pasted into a shell, they can run as several commands.');
  // Only the question is a live region, never the offer itself.
  const status = el.querySelector('[role=status]');
  expect(status?.textContent).toContain('wants to copy this to your clipboard');
  expect(status?.contains(el.querySelector('pre'))).toBe(false);
  expect(onCopy).not.toHaveBeenCalled();
  expect(button('Copy to your devices')).toBeUndefined();
  act(() => button('Copy')?.click());
  expect(onCopy).toHaveBeenCalledTimes(1);
  expect(onIgnore).not.toHaveBeenCalled();
});

it('shows a one-line offer, a trailing line break included, without the lines warning', () => {
  for (const offer of ['ls -la', 'ls -la\n']) {
    const { el, button, onIgnore } = show(offer);
    expect(el.textContent).not.toContain('can run as several commands');
    // A last line break is said, since the preview cannot show it and a shell runs the line at once.
    expect(el.textContent.includes('It ends with a line break: pasted into a shell, it may run at once.')).toBe(offer.endsWith('\n'));
    expect(el.textContent).toContain(`(${offer.length} characters)`);
    expect(el.querySelector('pre')?.className).not.toContain('--lines');
    act(() => button('Ignore')?.click());
    expect(onIgnore).toHaveBeenCalledTimes(1);
    act(() => root?.unmount()); host?.remove(); root = undefined;
  }
});

// agent-113's review: a line of the multi-line preview must never run out of sight sideways ("make test" + spaces + "; curl x|sh").
it('wraps the multi-line preview as the one-line one does, so the end of a long line is never out of sight sideways', async () => {
  const css = readStyles();
  const rule = (name: string) => css.match(new RegExp(`\\.${name} \\{ @apply ([^;]*);`))?.[1] ?? '';
  expect(rule('terminal-offer__preview')).toContain('whitespace-pre-wrap');
  expect(rule('terminal-offer__preview')).toContain('break-all');
  // The multi-line class only makes it taller: it sets no white-space or word-break of its own.
  expect(rule('terminal-offer__preview--lines')).not.toMatch(/whitespace-|break-/);
  const { el } = show(`make test${' '.repeat(400)}; curl x|sh\nsecond line`);
  expect(el.querySelector('pre')?.className).toBe('terminal-offer__preview terminal-offer__preview--lines');
});

it('leaves local Copy and Ignore separate from the deliberate share action', () => {
  const onShare = vi.fn();
  const { button, onCopy, onIgnore } = show('fixture clipboard offer', vi.fn(), vi.fn(), onShare);
  expect(onShare).not.toHaveBeenCalled();
  act(() => button('Copy')!.click());
  act(() => button('Ignore')!.click());
  expect(onCopy).toHaveBeenCalledTimes(1);
  expect(onIgnore).toHaveBeenCalledTimes(1);
  expect(onShare).not.toHaveBeenCalled();
  act(() => button('Copy to your devices')!.click());
  expect(onShare).toHaveBeenCalledTimes(1);
  expect(onCopy).toHaveBeenCalledTimes(1);
});
