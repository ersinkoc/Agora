// @vitest-environment jsdom
// t-6188: the Clipboard tab: the copies made in this window, a click pasting into the terminal used last, the other targets in the
// row's menu, a masked secret, and the history switch.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { registerClipboardTarget } from '../net/clipboardTarget';
import { copyHistory } from '../net/copyHistory';
import { ClipboardPanel } from './ClipboardPanel';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
const unregister: (() => void)[] = [];

function terminal(label: string, paste = vi.fn((_text: string, _refused: () => void) => true)) {
  const element = document.createElement('div');
  const field = document.createElement('textarea');
  element.append(field);
  document.body.append(element);
  element.getClientRects = () => [{}] as unknown as DOMRectList;
  unregister.push(registerClipboardTarget(element, paste, { label, machine: 'laptop', kind: 'terminal' }));
  return { field, paste };
}
const draw = () => act(() => root.render(<ClipboardPanel now={60_000} />));
const button = (name: RegExp) => [...host.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '') || name.test(b.getAttribute('aria-label') ?? ''));

beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  for (const off of unregister.splice(0)) off();
  copyHistory.setKeep(true);
  copyHistory.clear();
  document.body.replaceChildren();
});

describe('the Clipboard tab', () => {
  it('says what it is for while nothing was copied', () => {
    draw();
    expect(host.textContent).toContain('Nothing copied yet');
    expect(host.querySelector('[role=switch]')?.getAttribute('aria-checked')).toBe('true');
  });

  it('lists copies newest first with where they came from, and pastes one into the terminal used last', () => {
    const amber = terminal('claude · amber');
    const teal = terminal('codex · teal');
    copyHistory.record('first line\nsecond\nthird', { source: 'codex · teal', machine: 'server' });
    copyHistory.record('npm test');
    amber.field.focus();
    draw();
    const rows = [...host.querySelectorAll('[data-clipboard-item]')];
    expect(rows.map((row) => row.querySelector('.clipboard-row__text')?.textContent)).toEqual(['npm test', 'first line\nsecond\nthird']);
    expect(rows[1]?.textContent).toContain('server · codex · teal');
    expect(rows[1]?.textContent).toContain('3 lines');
    expect(rows[0]?.textContent).toContain('This window');
    const paste = rows[0]?.querySelector<HTMLButtonElement>('[data-clipboard-paste]');
    expect(paste?.textContent).toBe('Paste into claude · amber');
    act(() => paste?.click());
    expect(amber.paste).toHaveBeenCalledWith('npm test', expect.any(Function));
    expect(teal.paste).not.toHaveBeenCalled();
    expect(host.textContent).toContain('Pasted into claude · amber.');
  });

  it('says so when no terminal was used yet and more than one is open', () => {
    terminal('claude · amber');
    terminal('codex · teal');
    copyHistory.record('ls');
    draw();
    const paste = host.querySelector<HTMLButtonElement>('[data-clipboard-paste]');
    expect(paste?.disabled).toBe(true);
    expect(paste?.textContent).toBe('Click into a terminal first');
  });

  it('says when the terminal refused the paste', () => {
    const amber = terminal('claude · amber', vi.fn((_text: string, refused: () => void) => { refused(); return true; }));
    copyHistory.record('rm -rf build');
    amber.field.focus();
    draw();
    act(() => host.querySelector<HTMLButtonElement>('[data-clipboard-paste]')?.click());
    expect(host.textContent).toContain('claude · amber did not take the paste.');
  });

  it('masks a copy that looks like a secret until it is hovered or focused', () => {
    copyHistory.record('API_KEY=sk-proj-abcdefghijklmnopqrstuvwxyz012345');
    draw();
    const text = host.querySelector<HTMLElement>('.clipboard-row__text')!;
    expect(text.textContent).not.toContain('sk-proj');
    expect(text.getAttribute('aria-label')).toBe('Hidden text that looks like a secret. Hover or focus to show it.');
    act(() => text.focus());
    expect(text.textContent).toContain('sk-proj');
  });

  it('empties with Clear, and turning history off empties it and keeps it empty', () => {
    copyHistory.record('one');
    draw();
    act(() => button(/^Clear$/)?.click());
    expect(copyHistory.state().items).toEqual([]);
    copyHistory.record('two');
    draw();
    act(() => host.querySelector<HTMLButtonElement>('[role=switch]')?.click());
    expect(copyHistory.state()).toEqual({ items: [], keep: false });
    expect(host.textContent).toContain('History is off');
  });
});
