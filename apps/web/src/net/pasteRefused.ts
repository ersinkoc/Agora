// t-13191: Paste chosen from a menu or a button where the browser (or the desktop app's webview, as on Linux) refuses to read the
// clipboard. The window's notice says which keys paste there (components/PasteRefusedNotice.tsx) instead of nothing happening.
export type PasteInto = 'terminal' | 'field' | 'touch';
type Listener = () => void;
let refused: { into: PasteInto } | undefined;
const listeners = new Set<Listener>();
const tell = () => { for (const listener of listeners) listener(); };

export const pasteRefused = {
  get: (): { into: PasteInto } | undefined => refused,
  subscribe: (listener: Listener): (() => void) => { listeners.add(listener); return () => { listeners.delete(listener); }; },
  /** A new refusal is said again from the start. */
  show: (into: PasteInto): void => { refused = { into }; tell(); },
  /** The refusal, with the keyboard back in `el` (by `focus`), where the keys must go. An answer can come late (a browser's question left
   *  open): a person who has moved on to another field by then keeps the keyboard there. `pressed` is what had it at the press. */
  back: (into: PasteInto, el: Element, pressed: Element | null, focus: () => void): void => {
    const now = document.activeElement;
    if (!now || now === document.body || now === pressed || el.contains(now) || now.closest('[role=menu]')) focus();
    pasteRefused.show(into);
  },
  close: (): void => { if (refused === undefined) return; refused = undefined; tell(); },
};
