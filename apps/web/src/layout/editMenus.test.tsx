// @vitest-environment jsdom
// The window supplies contextual editing actions. A text field gets Cut, Copy, Paste and Select all; a link Open link and Copy
// link; selected text Copy; an element with a menu of its own puts Copy first when text is selected in it; anything else gets none.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { PasteRefusedNotice } from '../components/PasteRefusedNotice';
import { pasteRefused } from '../net/pasteRefused';
import { ContextMenuHost, LONG_PRESS_MS, closeContextMenu, contextMenu, openContextMenuNow } from './ContextMenu';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
const writeText = vi.fn(async (_text: string) => {});
const readText = vi.fn(async () => 'pasted');
beforeEach(() => {
  setLanguage('en');
  Object.defineProperty(navigator, 'clipboard', { value: { writeText, readText }, configurable: true });
  writeText.mockClear();
  readText.mockClear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => { closeContextMenu(); root.unmount(); });
  document.body.replaceChildren();
  window.getSelection()?.removeAllRanges();
});

const draw = (node: React.ReactNode) => act(() => root.render(<><ContextMenuHost />{node}</>));
/** A right click on `el`: whether the page took it (the browser's menu then stays shut). */
const rightClick = (el: Element | null): boolean => {
  const e = new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: 20, clientY: 30 });
  act(() => { el?.dispatchEvent(e); });
  return e.defaultPrevented;
};
const labels = () => openContextMenuNow()?.items.map((x) => `${x.label}${x.disabled ? ' (off)' : ''}`);
const item = (label: string) => openContextMenuNow()?.items.find((x) => x.label === label);
const selectText = (node: Node) => { const r = document.createRange(); r.selectNodeContents(node); const s = window.getSelection(); s?.removeAllRanges(); s?.addRange(r); };

describe('the window\'s own right-click menu (t-5511)', () => {
  it('keeps the web browser menu where there is nothing to act on', () => {
    draw(<div data-x="">plain words<input type="checkbox" aria-label="box" /></div>);
    expect(rightClick(host.querySelector('[data-x]'))).toBe(false);
    expect(openContextMenuNow()).toBeUndefined();
    expect(rightClick(host.querySelector('input'))).toBe(false);
    expect(openContextMenuNow()).toBeUndefined();
  });

  it('gives a text field Cut, Copy, Paste and Select all, as the field allows them', () => {
    draw(<><input aria-label="name" defaultValue="hello world" /><input aria-label="ro" readOnly defaultValue="fixed" /><input aria-label="pw" type="password" defaultValue="secret" /></>);
    const [name, ro, pw] = [...host.querySelectorAll('input')] as [HTMLInputElement, HTMLInputElement, HTMLInputElement];
    expect(rightClick(name)).toBe(true);
    expect(openContextMenuNow()?.label).toBe(t('ctx-field-menu'));
    expect(labels()).toEqual(['Cut (off)', 'Copy (off)', 'Paste', 'Select all']);
    name.setSelectionRange(0, 5);
    rightClick(name);
    expect(labels()).toEqual(['Cut', 'Copy', 'Paste', 'Select all']);
    ro.setSelectionRange(0, 3);
    rightClick(ro);
    expect(labels()).toEqual(['Cut (off)', 'Copy', 'Paste (off)', 'Select all']);
    pw.setSelectionRange(0, 3);
    rightClick(pw);
    expect(labels()).toEqual(['Cut (off)', 'Copy (off)', 'Paste', 'Select all']);
  });

  it('copies the field\'s selection, and pastes over it, reading the clipboard only on Paste\'s press', async () => {
    const changed = vi.fn();
    draw(<input aria-label="name" defaultValue="hello world" onChange={(e) => changed(e.target.value)} />);
    const name = host.querySelector('input') as HTMLInputElement;
    name.setSelectionRange(6, 11);
    rightClick(name);
    act(() => item('Copy')?.run?.());
    await act(async () => {});
    expect(writeText).toHaveBeenCalledWith('world');
    expect(readText).not.toHaveBeenCalled();
    rightClick(name);
    await act(async () => { item('Paste')?.run?.(); });
    expect(readText).toHaveBeenCalledTimes(1);
    expect(name.value).toBe('hello pasted');
    expect(changed).toHaveBeenLastCalledWith('hello pasted');
  });

  it('says which keys paste when the read is refused, with the field and its selection back in focus (t-13191)', async () => {
    readText.mockRejectedValueOnce(new DOMException('', 'NotAllowedError'));
    draw(<><textarea aria-label="note" defaultValue="hello world" /><PasteRefusedNotice mac={false} /></>);
    const note = host.querySelector('textarea') as HTMLTextAreaElement;
    note.focus(); note.setSelectionRange(6, 11);
    rightClick(note);
    note.blur();
    await act(async () => { item('Paste')?.run?.(); });
    expect(host.querySelector('[data-paste-refused]')?.textContent).toContain('Press Ctrl+V to paste');
    expect(document.activeElement).toBe(note);
    expect([note.selectionStart, note.selectionEnd, note.value]).toEqual([6, 11, 'hello world']);
    act(() => { note.dispatchEvent(new Event('paste', { bubbles: true })); });
    expect(host.querySelector('[data-paste-refused]')).toBeNull();
    act(() => pasteRefused.show('field'));
    draw(<PasteRefusedNotice mac />);
    expect(host.querySelector('[data-paste-refused]')?.textContent).toContain('⌘V');
    act(() => pasteRefused.close());
  });

  it('a late refusal says the keys but leaves the keyboard where the person has moved it (t-13191)', async () => {
    let refuse!: (e: unknown) => void;
    readText.mockImplementationOnce(() => new Promise((_, no) => { refuse = no; }));
    draw(<><textarea aria-label="note" defaultValue="x" /><input aria-label="other" /><PasteRefusedNotice mac={false} /></>);
    rightClick(host.querySelector('textarea'));
    act(() => { item('Paste')?.run?.(); });
    const other = host.querySelector('input') as HTMLInputElement;
    other.focus();
    await act(async () => { refuse(new DOMException('', 'NotAllowedError')); });
    expect(host.querySelector('[data-paste-refused]')).not.toBeNull();
    expect(document.activeElement).toBe(other);
    act(() => pasteRefused.close());
  });

  it('leaves Paste out where the clipboard cannot be read', () => {
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    draw(<textarea aria-label="note" defaultValue="x" />);
    rightClick(host.querySelector('textarea'));
    expect(labels()).toEqual(['Cut (off)', 'Copy (off)', 'Select all']);
  });

  it('gives a link Open link and Copy link, the address whole', async () => {
    draw(<a href="https://example.test/docs?q=1">docs</a>);
    const a = host.querySelector('a') as HTMLAnchorElement;
    expect(rightClick(a)).toBe(true);
    expect(openContextMenuNow()?.label).toBe(t('ctx-link-menu'));
    expect(labels()).toEqual(['Open link', 'Copy link']);
    act(() => item('Copy link')?.run?.());
    await act(async () => {});
    expect(writeText).toHaveBeenCalledWith('https://example.test/docs?q=1');
    const clicked = vi.fn((e: MouseEvent) => e.preventDefault());
    a.addEventListener('click', clicked);
    rightClick(a);
    act(() => item('Open link')?.run?.());
    expect(clicked).toHaveBeenCalledTimes(1);
  });

  it('offers Copy for selected text, and puts it first in an element\'s own menu', async () => {
    draw(<><p data-text="">some words</p><div data-own="" {...contextMenu('Row', () => [{ label: 'Open', run: () => {} }])}><span>row text</span></div></>);
    selectText(host.querySelector('[data-text]') as Node);
    rightClick(host.querySelector('[data-text]'));
    expect(openContextMenuNow()?.label).toBe(t('ctx-text-menu'));
    expect(labels()).toEqual(['Copy']);
    act(() => item('Copy')?.run?.());
    await act(async () => {});
    expect(writeText).toHaveBeenCalledWith('some words');
    selectText(host.querySelector('[data-own] span') as Node);
    rightClick(host.querySelector('[data-own] span'));
    expect(openContextMenuNow()?.label).toBe('Row');
    expect(labels()).toEqual(['Copy', 'Open']);
    act(() => closeContextMenu());
    window.getSelection()?.removeAllRanges();
    rightClick(host.querySelector('[data-own] span'));
    expect(labels()).toEqual(['Open']);
  });

  it('lets a field inside an element with a menu have the field\'s menu', () => {
    draw(<div {...contextMenu('Row', () => [{ label: 'Open', run: () => {} }])}><input aria-label="name" defaultValue="x" /></div>);
    rightClick(host.querySelector('input'));
    expect(openContextMenuNow()?.label).toBe(t('ctx-field-menu'));
  });

  it('opens the field menu on touch without reading the clipboard', () => {
    vi.useFakeTimers();
    try {
      draw(<input aria-label="name" defaultValue="x" />);
      const field = host.querySelector('input');
      act(() => field?.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerType: 'touch', isPrimary: true, pointerId: 1 })));
      act(() => { vi.advanceTimersByTime(LONG_PRESS_MS); });
      expect(openContextMenuNow()?.label).toBe(t('ctx-field-menu'));
      expect(readText).not.toHaveBeenCalled();
    } finally { vi.useRealTimers(); }
  });

  it('leaves touch editing to the system when the clipboard is unavailable', () => {
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    const pointer = (type: string) => act(() => { document.dispatchEvent(Object.assign(new Event('pointerdown', { bubbles: true }), { pointerType: type })); });
    draw(<><input aria-label="name" defaultValue="x" /><p>words</p></>);
    pointer('touch');
    expect(rightClick(host.querySelector('input'))).toBe(false);
    expect(openContextMenuNow()).toBeUndefined();
    pointer('mouse');
    expect(rightClick(host.querySelector('input'))).toBe(true);
    expect(openContextMenuNow()?.label).toBe(t('ctx-field-menu'));
  });
});
