import { useLayoutEffect, useRef, type RefObject } from 'react';

// React detaches refs before removing the DOM. Check ownership then, but wait for the
// commit to finish before looking for the next request. Never override a new focus.
export function onButtonRemoval(container: HTMLElement, target: () => HTMLElement | null) {
  const button = document.activeElement;
  if (!(button instanceof HTMLButtonElement) || !container.contains(button)) return;
  // A tap can focus the button too. Moving that focus to the composer would open the soft keyboard.
  if (!button.matches(':focus-visible')) return;
  queueMicrotask(() => {
    if (!button.isConnected && document.activeElement === document.body) target()?.focus();
  });
}

// A request's card, wherever it is drawn. The attention dialog keeps its own focus, and is in none of the regions.
const CARDS = '.approval-req, .pair-card, [data-needs-page]';
const REGION = '[data-pane], aside, .phone, main';

/** Focus on the element itself, never on a control in it: a second Enter must never answer another request. */
function focusOn(el: HTMLElement) {
  // Focusable only for this: a click in it keeps going to what it lands on.
  if (!el.hasAttribute('tabindex')) {
    el.tabIndex = -1;
    el.addEventListener('blur', function left() {
      // Another window in front is a blur too: the element is still the active one and must stay focusable.
      if (!document.hasFocus()) return;
      el.removeAttribute('tabindex');
      el.removeEventListener('blur', left);
    });
  }
  el.focus();
}

export function onRequestRemoval(request: HTMLElement) {
  const scope = request.closest('[data-chat-pane], .phone');
  const pane = scope?.querySelector('[data-chat-pane]') ?? scope;
  if (scope && pane?.matches('[data-chat-pane]')) {
    const next = () => {
      if (!pane.isConnected) return null;
      // Focus the card itself. A second Enter must never answer another request.
      return scope.querySelector<HTMLElement>('[data-pinned-request], .phone-asks [id^="phone-ask-"]')
        ?? pane.querySelector<HTMLTextAreaElement>('form textarea');
    };
    onButtonRemoval(request, next);
    return;
  }
  const at = document.activeElement;
  const region = request.closest(REGION);
  // A press of the pointer moves nothing.
  if (!region || !at || !request.contains(at) || !at.matches(':focus-visible')) return;
  const all = [...region.querySelectorAll<HTMLElement>(CARDS)];
  const mine = all.findIndex((card) => card === request || card.contains(request));
  // The next card, else the one before it, else one that took its page's place; with none left, the region's title.
  const near = [...all.slice(mine + 1), ...all.slice(0, Math.max(0, mine)).reverse()];
  queueMicrotask(() => {
    if (at.isConnected || document.activeElement !== document.body || !region.isConnected) return;
    const shown = (el: HTMLElement) => region.contains(el) && el.checkVisibility?.() !== false;
    const target = near.find(shown) ?? [...region.querySelectorAll<HTMLElement>(CARDS)].find(shown)
      ?? [...region.querySelectorAll<HTMLElement>('h1, h2')].find(shown) ?? (region as HTMLElement);
    focusOn(target);
  });
}

/** Keeps the keyboard's place in a request's card: a control that goes or is switched off while the card stays hands the focus to the
 *  card, and a card that goes hands it on (`onRequestRemoval`). Give the ref to the card. */
export function useRequestFocus<T extends HTMLElement>(): RefObject<T | null> {
  const box = useRef<T>(null);
  const control = useRef<HTMLElement | undefined>(undefined);
  useLayoutEffect(() => {
    const card = box.current;
    if (!card) return;
    const came = (e: FocusEvent) => { const el = e.target as HTMLElement; control.current = el !== card && el.matches(':focus-visible') ? el : undefined; };
    // Left by the person: the control is still there and on, and the window still has the focus.
    const went = () => { const el = control.current; if (el?.isConnected && !el.matches(':disabled') && document.hasFocus()) control.current = undefined; };
    card.addEventListener('focusin', came);
    card.addEventListener('focusout', went);
    return () => { card.removeEventListener('focusin', came); card.removeEventListener('focusout', went); onRequestRemoval(card); };
  }, []);
  useLayoutEffect(() => {
    const el = control.current;
    const at = document.activeElement;
    if (!box.current || !el || (at !== el && at !== document.body) || (el.isConnected && !el.matches(':disabled'))) return;
    control.current = undefined;
    focusOn(box.current);
  });
  return box;
}
