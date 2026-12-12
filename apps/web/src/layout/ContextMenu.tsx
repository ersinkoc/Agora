// Right-click menus (t-3729): the window's own menu on a tab, a pane, an agent, a card or a row, opened by a right click, by Shift+F10 or
// the Menu key on the focused element, and by a long press on a touch screen. Every item is also somewhere else (a ⋯ menu, the
// palette), so this menu is a shortcut, never the only route. One menu is open at a time, drawn by the one host the window mounts.
// A right click without an element menu can open a text field, link or selection menu (editMenus.ts). Otherwise the web engine
// handles the event and the desktop window suppresses the engine's menu.
import { t } from '../i18n';
import { isContextMenuKey } from '../keys/strokes';
import { useCallback, useEffect, useSyncExternalStore, type KeyboardEvent as ReactKeyboardEvent, type MouseEvent as ReactMouseEvent, type PointerEvent as ReactPointerEvent } from 'react';
import { type MenuItem, MenuList } from './Menu';
import { inDesktopApp } from '../net/desktopNotify';
import { copyItem, fieldItems, linkItems, textFieldOf } from './editMenus';

interface Open { id: number; label: string; items: MenuItem[]; x: number; y: number; opener: HTMLElement | null; back: HTMLElement | null; at: number }

let current: Open | undefined;
let serial = 0;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };

/** Opens the menu `label` with `items` at (`x`, `y`), the viewport point it was asked at; focus goes back to `opener` when it closes by key
 *  or by a choice (to what had the focus inside `opener` when it opened, if anything did). An empty list opens nothing. */
export function openContextMenu(label: string, items: MenuItem[], x: number, y: number, opener: HTMLElement | null = null): void {
  if (items.length === 0) return;
  // t-6385: focus goes back to what had it inside the opener (a card's button, where the card itself takes no focus), else the opener.
  const focused = typeof document !== 'undefined' ? document.activeElement : null;
  const back = focused instanceof HTMLElement && focused !== opener && opener?.contains(focused) ? focused : opener;
  current = { id: ++serial, label, items, x, y, opener, back, at: Date.now() };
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
    document.addEventListener('pointerdown', notePointer, true);
    document.addEventListener('contextmenu', takePress, true);
    document.addEventListener('contextmenu', answerRest);
    document.addEventListener('keydown', answerKey);
    document.addEventListener('pointerdown', beginRestPress);
    document.addEventListener('pointermove', movePress);
    document.addEventListener('pointerup', releasePress);
    document.addEventListener('pointercancel', releasePress);
    document.addEventListener('click', suppressPressClick, true);
    return () => {
      document.removeEventListener('mousedown', notePress, true);
      document.removeEventListener('pointerdown', notePointer, true);
      document.removeEventListener('contextmenu', takePress, true);
      document.removeEventListener('contextmenu', answerRest);
      document.removeEventListener('keydown', answerKey);
      document.removeEventListener('pointerdown', beginRestPress);
      document.removeEventListener('pointermove', movePress);
      document.removeEventListener('pointerup', releasePress);
      document.removeEventListener('pointercancel', releasePress);
      document.removeEventListener('click', suppressPressClick, true);
      endPress();
      pressed = undefined;
    };
  }, []);
  if (!open) return null;
  return (
    <MenuList key={open.id} label={open.label} root={open.items} anchor={anchor} align="start"
      onClose={(refocus) => { if (current?.id === open.id) closeContextMenu(); if (refocus) open.back?.focus({ preventScroll: true }); }} />
  );
}

// A right click inside these is not the element's: a text field's, a link's and a list box's go to the window-wide menu (answerRest), a
// terminal answers its own (renderer.ts).
const NATIVE = 'input, textarea, select, [contenteditable=""], [contenteditable=true], [contenteditable="plaintext-only"], .xterm, a[href]';
// On macOS, WebKit selects the word under the pointer on a right press, before the menu event comes. That word is not text the person
// selected, so what counts is the selection as it was when the button went down (a Control-click is the same press on a Mac).
const PRESS_FRESH_MS = 2000;
type PressSelection = { anchor: Node; text: string };
let rightPress: { at: number; target: EventTarget | null; selection?: PressSelection } | undefined;
const selectedOnPress = new WeakMap<MouseEvent, PressSelection | undefined>();
const pageSelection = () => (typeof window !== 'undefined' ? window.getSelection() : null);
function notePress(e: MouseEvent) {
  if (e.button !== 2 && !(e.button === 0 && e.ctrlKey)) { rightPress = undefined; return; }
  // Prefer pointerdown when present: the engine may change the selection before its compatibility mousedown.
  if (e.type === 'mousedown' && rightPress?.target === e.target) return;
  const sel = pageSelection();
  const selection = sel?.anchorNode && !sel.isCollapsed ? { anchor: sel.anchorNode, text: sel.toString() } : undefined;
  rightPress = { at: Date.now(), target: e.target, selection };
}
function takePress(e: MouseEvent) {
  const press = rightPress;
  rightPress = undefined;
  if (press?.target === e.target && Date.now() - press.at < PRESS_FRESH_MS) selectedOnPress.set(e, press.selection);
}
function leftToWindow(e: { target: EventTarget | null; currentTarget: HTMLElement }): boolean {
  const target = e.target as Element | null;
  const native = target?.closest?.(NATIVE);
  return !!native && native !== e.currentTarget && e.currentTarget.contains(native);
}
/** The text the person selected inside `within` (or anywhere, without it), as it was when the button went down; '' for none. */
function selectedText(within?: Node, event?: MouseEvent): string {
  const sel = pageSelection();
  if (event && selectedOnPress.has(event)) {
    const selection = selectedOnPress.get(event);
    if (!selection && sel && !sel.isCollapsed) sel.collapseToStart();
    return selection && (!within || within.contains(selection.anchor)) ? selection.text : '';
  }
  if (!sel || sel.isCollapsed || !sel.anchorNode || (within && !within.contains(sel.anchorNode))) return '';
  return sel.toString();
}
/** Where a menu opens: at the pointer for a right click, below the element for one from the keyboard (no button 2). */
function pointOf(e: MouseEvent, el: Element): { x: number; y: number } {
  if (e.button === 2 && (e.clientX || e.clientY)) return { x: e.clientX, y: e.clientY };
  const r = el.getBoundingClientRect();
  return { x: r.left, y: r.bottom };
}
/** Copy first when text is selected, then the element's own items under a line. */
const withCopy = (text: string, items: MenuItem[]): MenuItem[] =>
  (text ? [copyItem(text), ...items.map((item, i) => (i === 0 ? { ...item, divider: true } : item))] : items);

// A long press on a touch screen (or a pen's) is the system's: its text selection and its Paste stay, so answerRest leaves that event alone.
// The menu event says what made it where the engine sends a PointerEvent; elsewhere the last pointer that went down does.
let lastPointer: { at: number; type: string } | undefined;
function notePointer(e: PointerEvent) {
  notePress(e);
  pressed = undefined;
  endPress();
  lastPointer = { at: Date.now(), type: e.pointerType };
}
function byTouch(e: MouseEvent): boolean {
  const type = (e as Partial<PointerEvent>).pointerType || (lastPointer && Date.now() - lastPointer.at < PRESS_FRESH_MS ? lastPointer.type : '');
  return type === 'touch' || type === 'pen';
}

function targetMenu(target: Element | null, event?: MouseEvent): { element: Element; label: string; items: MenuItem[] } | undefined {
  const field = textFieldOf(target);
  if (field) return { element: field, label: t('ctx-field-menu'), items: fieldItems(field) };
  const link = target?.closest('a[href]');
  if (link instanceof HTMLAnchorElement) return {
    element: link, label: t('ctx-link-menu'), items: withCopy(selectedText(link, event), linkItems(link)),
  };
  const text = selectedText(undefined, event);
  if (text && target) return { element: target, label: t('ctx-text-menu'), items: [copyItem(text)] };
}

/** Keep the web engine's own menu where the page has no matching actions. */
function answerRest(e: MouseEvent): void {
  if (e.defaultPrevented) return;
  const target = e.target instanceof Element ? e.target : null;
  if (byTouch(e)) {
    if (target && (press?.element.contains(target) || pressed?.contains(target))) e.preventDefault();
    return;
  }
  const answer = targetMenu(target, e);
  if (!answer) { if (inDesktopApp()) e.preventDefault(); return; }
  e.preventDefault();
  const { element, label, items } = answer;
  const at = pointOf(e, element);
  openContextMenu(label, items, at.x, at.y, element instanceof HTMLElement ? element : null);
}
function answerKey(e: KeyboardEvent): void {
  if (e.defaultPrevented || !isContextMenuKey(e)) return;
  const target = e.target instanceof Element ? e.target : null;
  if (!target || target.closest('.xterm')) return;
  const answer = targetMenu(target);
  if (!answer) return;
  e.preventDefault();
  const { element, label, items } = answer;
  const bounds = element.getBoundingClientRect();
  openContextMenu(label, items, bounds.left, bounds.bottom, element instanceof HTMLElement ? element : null);
}

// A long press: a finger held still this long opens the menu where it is. A move past a few pixels is a scroll or a drag and cancels it.
export const LONG_PRESS_MS = 500;
const LONG_PRESS_SLOP = 10;
type PressPointer = Pick<PointerEvent, 'pointerId' | 'clientX' | 'clientY' | 'pointerType' | 'isPrimary'>;
let press: { element: HTMLElement; pointer: number; x: number; y: number; timer: ReturnType<typeof setTimeout> } | undefined;
let pressed: HTMLElement | undefined;
const endPress = () => { if (press) clearTimeout(press.timer); press = undefined; };
const isLongPress = (e: PressPointer) => e.isPrimary && (e.pointerType === 'touch' || e.pointerType === 'pen');
function beginPress(e: PressPointer, element: HTMLElement, open: (x: number, y: number) => void) {
  const { clientX: x, clientY: y, pointerId: pointer } = e;
  press = { element, pointer, x, y, timer: setTimeout(() => {
    press = undefined;
    if (!element.isConnected) return;
    const before = current;
    open(x, y);
    if (current !== before) pressed = element;
  }, LONG_PRESS_MS) };
}
function beginRestPress(e: PointerEvent) {
  if (!isLongPress(e) || press || !(e.target instanceof HTMLElement) || e.target.closest('.xterm')) return;
  const target = e.target;
  const field = textFieldOf(target);
  // A field without a clipboard reader keeps the system editing menu so the person can still paste.
  if (field && typeof navigator.clipboard?.readText !== 'function') return;
  const opener = field ?? target.closest('a[href]') ?? target;
  if (!field && opener === target && !target.matches('a[href]') && !selectedText()) return;
  beginPress(e, opener, (x, y) => {
    const answer = targetMenu(target);
    if (answer) openContextMenu(answer.label, answer.items, x, y, opener);
  });
}
function movePress(e: PointerEvent) {
  if (press?.pointer === e.pointerId && Math.hypot(e.clientX - press.x, e.clientY - press.y) > LONG_PRESS_SLOP) endPress();
}
function releasePress(e: PointerEvent) { if (press?.pointer === e.pointerId) endPress(); }
function suppressPressClick(e: MouseEvent) {
  if (!pressed || !(e.target instanceof Node) || !pressed.contains(e.target)) return;
  pressed = undefined;
  e.preventDefault();
  e.stopPropagation();
}

/** The handlers that give an element a right-click menu. `items` is read when the menu opens. Spread them on the element, merged with its
 *  own handlers by [`mergeHandlers`]. The innermost element with a menu answers; the ones around it do not. */
export function contextMenu(label: string, items: () => MenuItem[]) {
  const optionsFor = (el: HTMLElement, event?: MouseEvent) => withCopy(selectedText(el, event), items());
  const openFor = (el: HTMLElement, x: number, y: number) => openContextMenu(label, optionsFor(el), x, y, el);
  return {
    onContextMenu: (e: ReactMouseEvent<HTMLElement>) => {
      if (e.defaultPrevented || leftToWindow(e)) return;
      const options = optionsFor(e.currentTarget, e.nativeEvent);
      if (!options.length && !inDesktopApp()) return;
      e.preventDefault();
      e.stopPropagation();
      // A touch screen's own long-press menu event right after ours opened one is the same press.
      if (current && current.opener === e.currentTarget && Date.now() - current.at < 800) return;
      // A right click opens at the pointer; one from the keyboard (no button 2, as browsers send for the Menu key) below the element.
      // Text selected in the element puts Copy first (t-5511).
      const at = pointOf(e.nativeEvent, e.currentTarget);
      openContextMenu(label, options, at.x, at.y, e.currentTarget);
    },
    onKeyDown: (e: ReactKeyboardEvent<HTMLElement>) => {
      if (e.defaultPrevented || !isContextMenuKey(e) || leftToWindow(e)) return;
      const options = optionsFor(e.currentTarget);
      if (!options.length) return;
      e.preventDefault();
      e.stopPropagation();
      const bounds = e.currentTarget.getBoundingClientRect();
      openContextMenu(label, options, bounds.left, bounds.bottom, e.currentTarget);
    },
    onPointerDown: (e: ReactPointerEvent<HTMLElement>) => {
      if (!isLongPress(e) || leftToWindow(e) || press) return;
      const element = e.currentTarget;
      beginPress(e, element, (x, y) => openFor(element, x, y));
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
