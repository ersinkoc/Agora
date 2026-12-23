// t-5511: the window's own right-click menu where the browser's used to open: a text field (Cut, Copy, Paste, Select all), a link (Open
// link, Copy link) and text the person selected (Copy). Each item does what the browser's did, and only when the person chose it: the
// clipboard is read only on Paste's press (the browser may ask first), and where it cannot be read Paste is not offered.
import { t } from '../i18n';
import { copyOrSay } from '../net/copyRefused';
import { pasteRefused } from '../net/pasteRefused';
import { copiedFrom } from '../net/clipboardTarget';
import { copyHistory } from '../net/copyHistory';
import type { MenuItem } from './Menu';

type Field = HTMLInputElement | HTMLTextAreaElement;
/** Input types whose text can be cut, copied and pasted. */
const TEXT_TYPES = new Set(['text', 'search', 'url', 'tel', 'password']);
/** The elements a field menu answers: text inputs, text areas and editable regions. */
export const FIELD = 'input, textarea, [contenteditable=""], [contenteditable="true"], [contenteditable="plaintext-only"]';

/** The text field `el` is (or is in), when it is one: a checkbox or a button is not. */
export function textFieldOf(el: Element | null): Field | HTMLElement | undefined {
  const f = el?.closest?.(FIELD);
  if (!f) return undefined;
  if (f instanceof HTMLInputElement) return TEXT_TYPES.has(f.type || 'text') ? f : undefined;
  return f as Field | HTMLElement;
}

const isField = (el: Element): el is Field => el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement;
const exec = (command: string, value?: string): boolean => {
  try { return typeof document.execCommand === 'function' && document.execCommand(command, false, value); } catch { return false; }
};

// t-6417: a refused copy is said in the window's notice (net/copyRefused.ts), with the text to copy by hand.
const copyText = (text: string): Promise<boolean> => copyOrSay(text);

const canRead = () => typeof navigator !== 'undefined' && typeof navigator.clipboard?.readText === 'function';

/** A field's menu: Cut, Copy, Paste and Select all, as the field allows them. The selection is taken now and put back before each acts,
 *  since the menu takes the focus while it is open. */
export function fieldItems(el: Field | HTMLElement): MenuItem[] {
  const field = isField(el) ? el : undefined;
  let start: number | null = null;
  let end: number | null = null;
  try { start = field?.selectionStart ?? null; end = field?.selectionEnd ?? null; } catch { /* a type without a selection */ }
  const sel = window.getSelection();
  const range = !field && sel && sel.rangeCount > 0 && el.contains(sel.anchorNode) && el.contains(sel.focusNode) ? sel.getRangeAt(0).cloneRange() : undefined;
  const text = field ? (start !== null && end !== null ? field.value.slice(start, end) : '') : range?.toString() ?? '';
  const editable = field ? !field.readOnly && !field.disabled : el.isContentEditable;
  const secret = field instanceof HTMLInputElement && field.type === 'password';
  const restore = () => {
    el.focus({ preventScroll: true });
    if (field && start !== null && end !== null) { try { field.setSelectionRange(start, end); } catch { /* no selection here */ } }
    else if (range) { const s = window.getSelection(); s?.removeAllRanges(); s?.addRange(range); }
  };
  // Typing the text in keeps the field's undo and tells the page it changed; where that is not possible, the value is set the plain way
  // and the page told with an input event.
  const originalValue = field?.value;
  const insert = (value: string) => {
    if (field && field.value !== originalValue) return;
    if (!el.isConnected || (field ? field.readOnly || field.disabled : !el.isContentEditable)) return;
    restore();
    if (exec('insertText', value)) return;
    if (field && start !== null && end !== null) {
      field.setRangeText(value, start, end, 'end');
      field.dispatchEvent(new Event('input', { bubbles: true }));
    }
  };
  const items: MenuItem[] = [
    { label: t('ctx-cut'), disabled: !text || !editable || secret, run: () => { restore(); if (!exec('cut')) void copyText(text).then((ok) => { if (ok) insert(''); }); } },
    { label: t('ctx-copy'), disabled: !text || secret, run: () => { restore(); if (exec('copy')) copyHistory.record(text, copiedFrom()); else void copyText(text); } },
  ];
  if (canRead()) {
    items.push({ label: t('ctx-paste'), disabled: !editable, run: () => {
      const pressed = document.activeElement;
      void navigator.clipboard.readText().then((value) => { if (value) insert(value); },
        // The keys that paste need the field in focus, with the selection they replace.
        () => { if (el.isConnected) pasteRefused.back('field', el, pressed, restore); });
    } });
  }
  items.push({ label: t('ctx-select-all'), divider: true, run: () => {
    el.focus({ preventScroll: true });
    if (field) field.select();
    else { const s = window.getSelection(); const r = document.createRange(); r.selectNodeContents(el); s?.removeAllRanges(); s?.addRange(r); }
  } });
  return items;
}

/** A link's menu: Open link, as a click on it does (the window's own routes and its opener for others), and Copy link, its address whole. */
export function linkItems(a: HTMLAnchorElement): MenuItem[] {
  return [
    { label: t('ctx-open-link'), run: () => a.click() },
    { label: t('ctx-copy-link'), run: () => { void copyText(a.href); } },
  ];
}

/** Copy for text the person selected, taken when the menu opens. */
export const copyItem = (text: string): MenuItem => ({ label: t('ctx-copy'), run: () => { void copyText(text); } });
