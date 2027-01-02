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
const CARDS = '.approval-req, .pair-card, [data-needs-page], .phone-dock';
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

/** `lost`: the control of this card the keyboard was on when the focus fell to the page (switched off, drawn anew) before the card went. */
export function onRequestRemoval(request: HTMLElement, lost?: HTMLElement) {
  const scope = request.closest('[data-chat-pane], .phone');
  const pane = scope?.querySelector('[data-chat-pane]') ?? scope;
  if (scope && pane?.matches('[data-chat-pane]')) {
    const next = () => {
      if (!pane.isConnected) return null;
      // Focus the card itself. A second Enter must never answer another request.
      // On a phone the next request stands in the bar at the bottom (t-19125); the lines above it come after.
      return scope.querySelector<HTMLElement>('.phone-dock')
        ?? scope.querySelector<HTMLElement>('[data-pinned-request], .phone-asks [id^="phone-ask-"]')
        ?? pane.querySelector<HTMLTextAreaElement>('form textarea');
    };
    onButtonRemoval(request, next);
    return;
  }
  const region = request.closest(REGION);
  const on = document.activeElement;
  // A press of the pointer moves nothing.
  const held = on === document.body ? lost && document.hasFocus() : on && request.contains(on) && on.matches(':focus-visible');
  if (!region || !held) return;
  const all = [...region.querySelectorAll<HTMLElement>(CARDS)];
  const mine = all.findIndex((card) => card === request || card.contains(request));
  // The next card, else the one before it, else one that took its page's place; with none left, the region's title.
  const near = [...all.slice(mine + 1), ...all.slice(0, Math.max(0, mine)).reverse()];
  queueMicrotask(() => {
    if (request.isConnected || document.activeElement !== document.body || !region.isConnected) return;
    const shown = (el: HTMLElement) => region.contains(el) && el.checkVisibility?.() !== false;
    const first = (what: string) => [...region.querySelectorAll<HTMLElement>(what)].find(shown);
    const card = near.find(shown) ?? first(CARDS);
    if (card) focusOn(card); else focusTitle(region as HTMLElement, first);
  });
}

/** The title of the region, and of the page that takes its place while the keyboard is still there: after the last answer the agent
 *  waits a moment longer, so Home draws "One agent needs you" first and its calm page right after. */
function focusTitle(region: HTMLElement, first: (what: string) => HTMLElement | undefined) {
  let title = first('h1, h2') ?? region;
  focusOn(title);
  // A press on an empty spot leaves the focus nowhere too: the person moved on.
  const end = () => { pages.disconnect(); document.removeEventListener('pointerdown', end, true); };
  const pages = new MutationObserver(() => {
    if (title.isConnected && document.activeElement === title) return;
    // Gone with the focus on it; anything else is the person's own move.
    if (title.isConnected || document.activeElement !== document.body || !region.isConnected) { end(); return; }
    title = first(CARDS) ?? first('h1, h2') ?? region;
    focusOn(title);
  });
  pages.observe(region, { childList: true, subtree: true });
  document.addEventListener('pointerdown', end, true);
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
    // Left by the person: to another control, or with a press of the pointer. To nothing at all, the page took it away.
    const went = (e: FocusEvent) => { if (e.relatedTarget) control.current = undefined; };
    const pressed = () => { control.current = undefined; };
    card.addEventListener('focusin', came);
    card.addEventListener('focusout', went);
    document.addEventListener('pointerdown', pressed, true);
    return () => {
      card.removeEventListener('focusin', came);
      card.removeEventListener('focusout', went);
      document.removeEventListener('pointerdown', pressed, true);
      onRequestRemoval(card, control.current);
    };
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
