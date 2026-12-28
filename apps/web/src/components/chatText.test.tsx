// @vitest-environment jsdom
// t-16001: a reply's table, quote and code: no frames, "Wrap lines", and a keyboard stop only while there is something to scroll to (t-16191).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { Item } from './ChatEntry';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
let sized: (() => void)[] = [];
beforeEach(() => {
  setLanguage('en');
  sized = [];
  vi.stubGlobal('ResizeObserver', class { constructor(private readonly on: () => void) { sized.push(() => this.on()); } observe() {} disconnect() {} });
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

const reply = (text: string) => act(() => root.render(<Item item={{ kind: 'reply', id: 'r7', text, atMs: 0 }} notice={() => null} />));

describe('the text of a reply', () => {
  it('wraps code only when asked, and copies it either way', () => {
    reply('```ts\nconst a = 1;\n```');
    const pre = () => host.querySelector('[data-code-block] pre') as HTMLElement;
    const wrap = host.querySelector<HTMLButtonElement>('[data-wrap]') as HTMLButtonElement;
    expect(wrap.textContent).toBe('Wrap lines');
    expect(wrap.getAttribute('aria-pressed')).toBe('false');
    expect(pre().className).not.toContain('whitespace-pre-wrap');
    act(() => wrap.click());
    expect(wrap.getAttribute('aria-pressed')).toBe('true');
    expect(pre().className).toContain('whitespace-pre-wrap');
    expect(host.querySelector('[data-code-block] [aria-label="Copy"]')).not.toBeNull();
  });

  it('makes a table a keyboard stop with a name only while it is wider than its place', () => {
    reply('| a | b |\n|---|---|\n| 1 | 2 |');
    const box = host.querySelector('[data-scroll-box]') as HTMLElement;
    expect(box.querySelector('table')).not.toBeNull();
    expect(box.hasAttribute('tabindex')).toBe(false);
    let wide = 900;
    Object.defineProperty(box, 'scrollWidth', { get: () => wide });
    Object.defineProperty(box, 'clientWidth', { get: () => 300 });
    act(() => sized.forEach((f) => f()));
    expect(box.getAttribute('tabindex')).toBe('0');
    expect(box.getAttribute('role')).toBe('group');
    expect(box.getAttribute('aria-label')).toBe('Table');
    wide = 300;
    act(() => sized.forEach((f) => f()));
    expect(box.hasAttribute('tabindex')).toBe(false);
  });

  it('says which entry of the log it is', () => {
    reply('hello');
    expect(host.querySelector('[data-line="7"]')).not.toBeNull();
  });
});
