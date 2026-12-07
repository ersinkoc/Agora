// Right-click menus (t-3729): the window's own menu on a tab, a pane, an agent, a card or a row, opened by a right click, by Shift+F10 or
// the Menu key on the focused element, and by a long press on a touch screen. Every item is also somewhere else (a ⋯ menu, the
// palette), so this menu is a shortcut, never the only route. One menu is open at a time, drawn by the one host the window mounts.
import { useCallback, useEffect, useSyncExternalStore, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent } from 'react';
import { type MenuItem, MenuList } from './Menu';

interface Open { id: number; label: string; items: MenuItem[]; x: number; y: number; opener: HTMLElement | null; at: number }

let current: Open | undefined;
let serial = 0;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };

/** Opens the menu `label` with `items` at (`x`, `y`), the viewport point it was asked at; focus goes back to `opener` when it closes by key
 *  or by a choice. An empty list opens nothing. */
export function openContextMenu(label: string, items: MenuItem[], x: number, y: number, opener: HTMLElement | null = null): void {
  if (items.length === 0) return;
  current = { id: ++serial, label, items, x, y, opener, at: Date.now() };
  emit();
}
export function closeContextMenu(): void {
  if (!current) return;
  current = undefined;
  emit();
}
/** The menu open now (for tests and the e2e). */
export const openContextMenuNow = (): { label: string; items: readonly MenuItem[] } | undefined => current;

/** The one place the open menu is drawn. The window mounts it once. */
export function ContextMenuHost() {
  const open = useSyncExternalStore(subscribe, () => current, () => undefined);
  const x = open?.x ?? 0;
  const y = open?.y ?? 0;
  const anchor = useCallback(() => ({ left: x, right: x, top: y, bottom: y, width: 0, height: 0, x, y, toJSON() {} }) as DOMRect, [x, y]);
  useEffect(() => {
    document.addEventListener('mousedown', notePress, true);
    return () => document.removeEventListener('mousedown', notePress, true);
  }, []);
  if (!open) return null;
  return (
    <MenuList key={open.id} label={open.label} root={open.items} anchor={anchor} align="start"
      onClose={(refocus) => { if (current?.id === open.id) closeContextMenu(); if (refocus) open.opener?.focus({ preventScroll: true }); }} />
  );
}

// A right click inside these keeps the browser's own menu: a text field's copy and paste, a terminal's own selection, a link's "open in
// new tab", and text the person selected to copy.
const NATIVE = 'input, textarea, select, [contenteditable=""], [contenteditable=true], .xterm, a[href]';
// On macOS, WebKit selects the word under the pointer on a right press, before the menu event comes. That word is not text the person
// selected, so what counts is the selection as it was when the button went down (a Control-click is the same press on a Mac).
const PRESS_FRESH_MS = 2000;
let rightPress: { at: number; selected: boolean } | undefined;
const pageSelection = () => (typeof window !== 'undefined' ? window.getSelection() : null);
function notePress(e: MouseEvent) {
  if (e.button !== 2 && !(e.button === 0 && e.ctrlKey)) return;
  const sel = pageSelection();
  rightPress = { at: Date.now(), selected: !!sel && !sel.isCollapsed };
}
function wantsNative(e: ReactMouseEvent<HTMLElement>): boolean {
  const target = e.target as Element | null;
  const native = target?.closest?.(NATIVE);
  if (native && native !== e.currentTarget && e.currentTarget.contains(native)) return true;
  const sel = pageSelection();
  if (!sel || sel.isCollapsed || !sel.anchorNode || !e.currentTarget.contains(sel.anchorNode)) return false;
  if (rightPress && Date.now() - rightPress.at < PRESS_FRESH_MS && !rightPress.selected) {
    sel.collapseToStart(); // the word WebKit selected goes, so the menu is not drawn over a highlight the person did not make
    return false;
  }
  return true;
}

// A long press: a finger held still this long opens the menu where it is. A move past a few pixels is a scroll or a drag and cancels it.
export const LONG_PRESS_MS = 500;
const LONG_PRESS_SLOP = 10;
let press: { pointer: number; x: number; y: number; timer: ReturnType<typeof setTimeout> } | undefined;
let pressed: HTMLElement | undefined; // the element whose long press opened a menu: its next click is not a click
const endPress = () => { if (press) clearTimeout(press.timer); press = undefined; };

const isMenuKey = (e: ReactKeyboardEvent) => e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey);

/** The handlers that give an element a right-click menu. `items` is read when the menu opens. Spread them on the element, merged with its
 *  own handlers by [`mergeHandlers`]. The innermost element with a menu answers; the ones around it do not. */
export function contextMenu(label: string, items: () => MenuItem[]) {
  const openFor = (el: HTMLElement, x: number, y: number) => openContextMenu(label, items(), x, y, el);
  return {
    onContextMenu: (e: ReactMouseEvent<HTMLElement>) => {
      if (e.defaultPrevented || wantsNative(e)) return;
      e.preventDefault();
      e.stopPropagation();
      // A touch screen's own long-press menu event right after ours opened one is the same press.
      if (current && current.opener === e.currentTarget && Date.now() - current.at < 800) return;
      // A right click opens at the pointer; one from the keyboard (no button 2, as browsers send for the Menu key) below the element.
      if (e.button === 2 && (e.clientX || e.clientY)) openFor(e.currentTarget, e.clientX, e.clientY);
      else { const r = e.currentTarget.getBoundingClientRect(); openFor(e.currentTarget, r.left, r.bottom); }
    },
    onKeyDown: (e: ReactKeyboardEvent<HTMLElement>) => {
      if (e.defaultPrevented || !isMenuKey(e)) return;
      e.preventDefault();
      e.stopPropagation();
      const r = e.currentTarget.getBoundingClientRect();
      openFor(e.currentTarget, r.left, r.bottom);
    },
    onPointerDown: (e: ReactPointerEvent<HTMLElement>) => {
      if (e.pointerType !== 'touch' || !e.isPrimary) return;
      endPress();
      const el = e.currentTarget;
      const { clientX: x, clientY: y, pointerId } = e;
      press = { pointer: pointerId, x, y, timer: setTimeout(() => { press = undefined; pressed = el; openFor(el, x, y); }, LONG_PRESS_MS) };
    },
    onPointerMove: (e: ReactPointerEvent<HTMLElement>) => {
      if (press && press.pointer === e.pointerId && Math.hypot(e.clientX - press.x, e.clientY - press.y) > LONG_PRESS_SLOP) endPress();
    },
    onPointerUp: (e: ReactPointerEvent<HTMLElement>) => { if (press?.pointer === e.pointerId) endPress(); },
    onPointerCancel: (e: ReactPointerEvent<HTMLElement>) => { if (press?.pointer === e.pointerId) endPress(); },
    onClickCapture: (e: ReactMouseEvent<HTMLElement>) => {
      if (pressed !== e.currentTarget) return;
      pressed = undefined;
      e.preventDefault();
      e.stopPropagation();
    },
  };
}

type Handlers = Partial<Record<string, ((e: never) => void) | undefined>>;
/** Several handler sets on one element: handlers of the same event run in order (the right-click menu's first, so a key it takes is
 *  marked handled before the element's own key handler sees it). */
export function mergeHandlers<T extends Handlers>(...sets: Handlers[]): T {
  const out: Record<string, (e: never) => void> = {};
  for (const set of sets) {
    for (const [name, fn] of Object.entries(set)) {
      if (!fn) continue;
      const before = out[name];
      out[name] = before ? (e: never) => { before(e); fn(e); } : fn;
    }
  }
  return out as T;
}
