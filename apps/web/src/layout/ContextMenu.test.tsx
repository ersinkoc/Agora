// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { ContextMenuHost, LONG_PRESS_MS, closeContextMenu, contextMenu, mergeHandlers, openContextMenuNow } from './ContextMenu';
import type { MenuItem } from './Menu';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => closeContextMenu());
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

const menu = () => document.body.querySelector<HTMLElement>('[role=menu]');
const labels = () => [...(menu()?.querySelectorAll('[role^=menuitem]') ?? [])].map((b) => b.textContent);
const fire = (el: Element, type: string, init: Record<string, unknown> = {}) => {
  // jsdom has no PointerEvent: a MouseEvent with the pointer's fields is what React reads.
  const e = new MouseEvent(type, { bubbles: true, cancelable: true, ...init });
  for (const [k, v] of Object.entries(init)) if (!(k in e)) Object.defineProperty(e, k, { value: v });
  act(() => { el.dispatchEvent(e); });
  return e;
};

function Row({ items, onClick, inner }: { items: MenuItem[]; onClick?: () => void; inner?: MenuItem[] }) {
  return (
    <div>
      <div data-testid="row" tabIndex={0} {...mergeHandlers(contextMenu('Row menu', () => items), { onClick })}>
        Row
        <input data-testid="field" />
        {inner && <span data-testid="inner" {...contextMenu('Inner menu', () => inner)}>Inner</span>}
      </div>
      <ContextMenuHost />
    </div>
  );
}
const row = () => host.querySelector('[data-testid=row]') as HTMLElement;

describe('the right-click menu', () => {
  it('opens at the pointer on a right click, and a choice runs and closes it', () => {
    const close = vi.fn();
    act(() => root.render(<Row items={[{ label: 'Close', run: close }, { label: 'Close others', disabled: true }]} />));
    const e = fire(row(), 'contextmenu', { button: 2, clientX: 40, clientY: 60 });
    expect(e.defaultPrevented).toBe(true);
    expect(menu()?.getAttribute('aria-label')).toBe('Row menu');
    expect(labels()).toEqual(['Close', 'Close others']);
    expect(menu()?.style.position).toBe('fixed');
    act(() => (menu()?.querySelector('[role=menuitem]') as HTMLElement).click());
    expect(close).toHaveBeenCalledOnce();
    expect(menu()).toBeNull();
  });
  it('opens from the keyboard with Shift+F10 or the Menu key, and Escape gives focus back', () => {
    act(() => root.render(<Row items={[{ label: 'Open' }]} />));
    row().focus();
    act(() => { row().dispatchEvent(new KeyboardEvent('keydown', { key: 'F10', shiftKey: true, bubbles: true, cancelable: true })); });
    expect(labels()).toEqual(['Open']);
    expect(document.activeElement?.getAttribute('role')).toBe('menuitem');
    act(() => { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); });
    expect(menu()).toBeNull();
    expect(document.activeElement).toBe(row());
    act(() => { row().dispatchEvent(new KeyboardEvent('keydown', { key: 'ContextMenu', bubbles: true, cancelable: true })); });
    expect(labels()).toEqual(['Open']);
    // F10 alone is not the menu key.
    act(() => closeContextMenu());
    act(() => { row().dispatchEvent(new KeyboardEvent('keydown', { key: 'F10', bubbles: true, cancelable: true })); });
    expect(menu()).toBeNull();
  });
  it('the innermost element with a menu answers, and a text field gets the window\'s field menu, never the browser\'s (t-5511)', () => {
    act(() => root.render(<Row items={[{ label: 'Outer' }]} inner={[{ label: 'Inner item' }]} />));
    fire(host.querySelector('[data-testid=inner]') as Element, 'contextmenu', { button: 2, clientX: 5, clientY: 5 });
    expect(openContextMenuNow()?.label).toBe('Inner menu');
    act(() => closeContextMenu());
    const e = fire(host.querySelector('[data-testid=field]') as Element, 'contextmenu', { button: 2, clientX: 5, clientY: 5 });
    expect(e.defaultPrevented).toBe(true);
    expect(openContextMenuNow()?.label).toBe('Edit');
  });
  it('text the person selected puts Copy first (t-5511); the word a Mac selects on the right press itself does not', () => {
    act(() => root.render(<Row items={[{ label: 'Open' }]} />));
    const word = row().firstChild as Text;
    const select = () => { const r = document.createRange(); r.setStart(word, 0); r.setEnd(word, 3); getSelection()?.removeAllRanges(); getSelection()?.addRange(r); };
    // Selected before the press: Copy first, then the row's own items, and never the browser's menu.
    select();
    fire(row(), 'mousedown', { button: 2 });
    let e = fire(row(), 'contextmenu', { button: 2, clientX: 5, clientY: 5 });
    expect(e.defaultPrevented).toBe(true);
    expect(labels()).toEqual(['Copy', 'Open']);
    act(() => closeContextMenu());
    // WebKit can also clear a real selection before contextmenu. Copy uses the text from the right press.
    select();
    fire(row(), 'pointerdown', { button: 2, pointerType: 'mouse' });
    getSelection()?.removeAllRanges();
    fire(row(), 'contextmenu', { button: 2 });
    expect(labels()).toEqual(['Copy', 'Open']);
    act(() => closeContextMenu());
    // Nothing selected at the press, the word selected by WebKit before the menu event: the window's menu, and the highlight goes.
    getSelection()?.removeAllRanges();
    for (const press of [{ button: 2 }, { button: 0, ctrlKey: true }]) {
      fire(row(), 'mousedown', press);
      select();
      e = fire(row(), 'contextmenu', { button: 2, clientX: 5, clientY: 5 });
      expect(e.defaultPrevented).toBe(true);
      expect(labels()).toEqual(['Open']);
      expect(getSelection()?.isCollapsed).toBe(true);
      act(() => closeContextMenu());
    }
    fire(row(), 'mousedown', { button: 2 });
    select();
    fire(row(), 'keydown', { key: 'F10', shiftKey: true });
    expect(labels()).toEqual(['Copy', 'Open']);
  });
  it('a long press on a touch screen opens it, and that press is not also a click', () => {
    vi.useFakeTimers();
    const click = vi.fn();
    act(() => root.render(<Row items={[{ label: 'Open' }]} onClick={click} />));
    fire(row(), 'pointerdown', { pointerType: 'touch', isPrimary: true, pointerId: 1, clientX: 10, clientY: 10 });
    act(() => { vi.advanceTimersByTime(LONG_PRESS_MS - 1); });
    expect(menu()).toBeNull();
    act(() => { vi.advanceTimersByTime(1); });
    expect(labels()).toEqual(['Open']);
    fire(row(), 'pointerup', { pointerType: 'touch', pointerId: 1 });
    fire(row(), 'click');
    expect(click).not.toHaveBeenCalled();
    // The next click is a click again.
    fire(row(), 'click');
    expect(click).toHaveBeenCalledOnce();
  });
  it('a finger that moves (a scroll) or lifts early opens nothing; a mouse press never starts a long press', () => {
    vi.useFakeTimers();
    act(() => root.render(<Row items={[{ label: 'Open' }]} />));
    fire(row(), 'pointerdown', { pointerType: 'touch', isPrimary: true, pointerId: 2, clientX: 10, clientY: 10 });
    fire(row(), 'pointermove', { pointerType: 'touch', pointerId: 2, clientX: 10, clientY: 30 });
    act(() => { vi.advanceTimersByTime(LONG_PRESS_MS * 2); });
    fire(row(), 'pointerdown', { pointerType: 'touch', isPrimary: true, pointerId: 3, clientX: 10, clientY: 10 });
    fire(row(), 'pointerup', { pointerType: 'touch', pointerId: 3 });
    act(() => { vi.advanceTimersByTime(LONG_PRESS_MS * 2); });
    fire(row(), 'pointerdown', { pointerType: 'mouse', isPrimary: true, pointerId: 4, clientX: 10, clientY: 10 });
    act(() => { vi.advanceTimersByTime(LONG_PRESS_MS * 2); });
    expect(menu()).toBeNull();
  });
  it('an empty list keeps the web browser menu', () => {
    act(() => root.render(<Row items={[]} />));
    const e = fire(row(), 'contextmenu', { button: 2, clientX: 1, clientY: 1 });
    expect(e.defaultPrevented).toBe(false);
    expect(menu()).toBeNull();
  });
});

describe('mergeHandlers', () => {
  it('runs the handlers of one event in order and keeps the others', () => {
    const seen: string[] = [];
    const merged = mergeHandlers<{ onKeyDown: (e: never) => void; onClick: (e: never) => void }>(
      { onKeyDown: () => seen.push('menu') }, { onKeyDown: () => seen.push('own'), onClick: () => seen.push('click') }, { onKeyDown: undefined });
    merged.onKeyDown(undefined as never);
    merged.onClick(undefined as never);
    expect(seen).toEqual(['menu', 'own', 'click']);
  });
});
