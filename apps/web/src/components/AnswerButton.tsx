import { useCallback, useLayoutEffect, useRef, type PointerEvent as ReactPointerEvent, type MouseEvent as ReactMouseEvent, type RefObject } from 'react';
import { t } from '../i18n';
import { ATTENTION_DWELL_MS, isTypingTarget } from '../net/attention';
import { Button, type ButtonProps } from './kit/Button';

// T44, by place (t-18637): every button that answers something (Allow, Deny, a switch's, Accept, Return) is this one. The lists' guard
// (`useAnswerGuard`) knows what its own list draws; a card can also be moved by what it cannot see, such as a line that opens above the
// list. So the button knows its own place on the screen, and a pointer's press sends nothing within ATTENTION_DWELL_MS of the button coming to
// where it is, by a move or because it was just drawn: it was aimed at what was there before.
// - Told by the browser, with no loop: an IntersectionObserver whose root is cut to the button's own place, so any move of it crosses the
//   edge, also from one fully visible place to another. It tells a frame late, so the press itself compares the place once more, as the
//   pointer goes down and at the click.
// - A person's own scroll is no move: only what is left of the way it went, once the scrolls of the boxes the person scrolled are taken off,
//   counts. A scroll nobody made (the list got shorter at its end, a script) is one.
// - Enter, Space and a click with no pointer (`detail` 0, as assistive technology sends) are aimed by focus, not by place, and never wait here.
// - The button does not change its look while it waits (a busy list would flicker). A refused press is said beside it, in a bubble that takes
//   no room, so nothing moves again because of it.

/** Less than this is no move: no answer is that small. */
const FAR_PX = 8;
const SCROLL_CHAIN_MS = 300;
const SAID_MS = 2500;

/** The place on the screen, and how far each box round it is scrolled. */
interface Spot { x: number; y: number; boxes: Map<Element, readonly [number, number]> }
const spotOf = (el: Element): Spot => {
  const { left: x, top: y } = el.getBoundingClientRect();
  const boxes = new Map<Element, readonly [number, number]>();
  for (let p = el.parentElement; p; p = p.parentElement) boxes.set(p, [p.scrollLeft, p.scrollTop]);
  return { x, y, boxes };
};

// Which box the person scrolled, and when: the one a wheel, a finger or a key that scrolls would move, then every scroll of that box that
// follows closely (a flick runs on by itself). Typing, a scroll of another box, and a box round or inside this one say nothing about it.
const KEYS: Readonly<Record<string, readonly [number, number]>> = {
  ArrowUp: [0, -1], PageUp: [0, -1], Home: [0, -1], ArrowDown: [0, 1], PageDown: [0, 1], End: [0, 1], ' ': [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0],
};
const scrolled = new WeakMap<Element, number>();
let finger: { x: number; y: number } | undefined;
let watching = 0;
const byPerson = (box: Element) => { const at = scrolled.get(box); return at !== undefined && performance.now() - at < SCROLL_CHAIN_MS; };
/** The nearest box round `from` that can still scroll that way; the page itself where none can. */
function boxFor(from: Element, dx: number, dy: number): Element {
  for (let p: Element | null = from; p && p !== document.documentElement; p = p.parentElement) {
    if (p.scrollHeight <= p.clientHeight && p.scrollWidth <= p.clientWidth) continue;
    const { overflowX, overflowY } = getComputedStyle(p);
    const y = /auto|scroll/.test(overflowY) && (dy > 0 ? p.scrollTop + p.clientHeight < p.scrollHeight - 1 : dy < 0 && p.scrollTop > 0);
    const x = /auto|scroll/.test(overflowX) && (dx > 0 ? p.scrollLeft + p.clientWidth < p.scrollWidth - 1 : dx < 0 && p.scrollLeft > (p.clientWidth - p.scrollWidth));
    if (y || x) return p;
  }
  return document.documentElement;
}
const byHand = (event: Event) => {
  const on = event.target;
  if (!(on instanceof Element)) return;
  let way: readonly [number, number] | undefined;
  if (event instanceof WheelEvent) way = [event.deltaX, event.deltaY];
  else if (event instanceof KeyboardEvent) way = isTypingTarget(on) ? undefined : event.shiftKey && event.key === ' ' ? [0, -1] : KEYS[event.key];
  else {
    const touch = (event as TouchEvent).touches[0];
    if (touch && finger && event.type === 'touchmove') way = [finger.x - touch.clientX, finger.y - touch.clientY];
    finger = touch && { x: touch.clientX, y: touch.clientY };
  }
  if (way && (way[0] || way[1])) scrolled.set(boxFor(on, way[0], way[1]), performance.now());
};
const onScroll = (event: Event) => {
  const box = event.target instanceof Document ? event.target.documentElement : event.target;
  if (box instanceof Element && byPerson(box)) scrolled.set(box, performance.now());
};
const HAND = ['wheel', 'touchstart', 'touchmove', 'keydown'] as const;
function watchScrolls(): () => void {
  if (watching++ === 0) {
    for (const kind of HAND) window.addEventListener(kind, byHand, { capture: true, passive: true });
    window.addEventListener('scroll', onScroll, { capture: true, passive: true });
  }
  return () => {
    if (--watching > 0) return;
    for (const kind of HAND) window.removeEventListener(kind, byHand, { capture: true });
    window.removeEventListener('scroll', onScroll, { capture: true });
  };
}

let bubble: HTMLElement | undefined;
let hide: ReturnType<typeof setTimeout> | undefined;
/** Says beside `at` that the press was not taken. Outside the page's flow: the button it speaks of may be gone, and nothing may move. */
function sayMoved(at: { left: number; top: number; bottom: number }): void {
  if (!bubble?.isConnected) {
    bubble = document.createElement('div');
    bubble.className = 'tip-bubble answer-moved';
    bubble.dataset.answerMoved = '';
    bubble.setAttribute('role', 'status');
    bubble.setAttribute('aria-live', 'polite');
    document.body.append(bubble);
  }
  bubble.hidden = false;
  bubble.dataset.answerMoved = String(Number(bubble.dataset.answerMoved) + 1); // how often it was said, for the checks in a browser
  bubble.textContent = t('answer-moved');
  const { width, height } = bubble.getBoundingClientRect();
  const above = at.top - height - 6;
  bubble.style.left = `${Math.max(8, Math.min(at.left, window.innerWidth - width - 8))}px`;
  bubble.style.top = `${above >= 8 ? above : Math.min(at.bottom + 6, window.innerHeight - height - 8)}px`;
  clearTimeout(hide);
  hide = setTimeout(() => { if (bubble) { bubble.textContent = ''; bubble.hidden = true; } }, SAID_MS);
}

/** The question a press asks: whether the button was moved a moment ago. It reads the place now. */
function usePlace(ref: RefObject<HTMLButtonElement | null>): () => boolean {
  // `undefined`: it has no place (not drawn). Getting one is a move, the first one too: what stood there before was something else.
  const last = useRef<Spot | undefined>(undefined);
  const movedAt = useRef(-Infinity);
  const look = useCallback(() => {
    const el = ref.current;
    if (!el) return;
    const now = spotOf(el), was = last.current;
    last.current = now;
    if (!was) { movedAt.current = performance.now(); return; }
    const far = (x: number, y: number) => Math.max(Math.abs(now.x - x), Math.abs(now.y - y)) > FAR_PX;
    if (!far(was.x, was.y)) { last.current = { ...now, x: was.x, y: was.y }; return; }
    // Where the person's own scrolls alone would have brought it.
    let { x, y } = was;
    for (const [box, [left, top]] of now.boxes) {
      const from = was.boxes.get(box);
      if (from && byPerson(box)) { x -= left - from[0]; y -= top - from[1]; }
    }
    if (far(x, y)) movedAt.current = performance.now();
  }, [ref]);
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    movedAt.current = performance.now();
    const unwatch = watchScrolls();
    const drawn = () => el.getClientRects().length > 0;
    if (typeof IntersectionObserver === 'undefined') { last.current = spotOf(el); return unwatch; }
    last.current = drawn() ? spotOf(el) : undefined;
    let place: IntersectionObserver | undefined;
    // Armed at the place it has now. The first call only says how much of it shows there: a part cut by a scroller is armed again as that part.
    const arm = (threshold: number) => {
      place?.disconnect();
      const r = el.getBoundingClientRect(), { clientWidth: w, clientHeight: h } = document.documentElement;
      const rootMargin = [r.top, w - r.right, h - r.bottom, r.left].map((n) => `${-Math.floor(n)}px`).join(' ');
      let first = true;
      place = new IntersectionObserver((entries) => {
        look();
        const ratio = entries[entries.length - 1]!.intersectionRatio;
        const now = el.getBoundingClientRect();
        const stays = first && now.top === r.top && now.left === r.left;
        first = false;
        if (stays && (ratio === threshold || ratio === 0)) return; // at rest, or nothing of it shows: then `sight` tells when it does
        arm(stays ? ratio : 1);
      }, { rootMargin, threshold: Math.max(1e-7, Math.min(1, threshold)) });
      place.observe(el);
    };
    // In sight or not, in every box that scrolls: below a fold its place says nothing, and it is taken anew as it comes into sight.
    const sight = new IntersectionObserver((entries) => {
      if (entries[entries.length - 1]!.isIntersecting) { look(); arm(1); return; }
      place?.disconnect();
      if (!drawn()) last.current = undefined;
    });
    sight.observe(el);
    return () => { sight.disconnect(); place?.disconnect(); unwatch(); };
  }, [ref, look]);
  return useCallback(() => { look(); return performance.now() - movedAt.current < ATTENTION_DWELL_MS; }, [look]);
}

/** The kit's button for an answer. It takes what `Button` takes; `bare`: only its own class names, for a look that is not the kit's. */
export function AnswerButton({ ref: outer, onClick, onPointerDown, bare, variant, size, ...rest }: ButtonProps & { bare?: boolean }) {
  const ref = useRef<HTMLButtonElement | null>(null);
  const moved = usePlace(ref);
  // Asked when the pointer goes down, for the click that belongs to it: a long hold does not wait a move out.
  const missed = useRef(false);
  const set = useCallback((el: HTMLButtonElement | null) => {
    ref.current = el;
    if (typeof outer === 'function') return outer(el);
    if (outer) outer.current = el;
  }, [outer]);
  const press = (event: ReactMouseEvent<HTMLButtonElement>) => {
    const late = missed.current;
    missed.current = false;
    if (event.detail > 0 && (moved() || late)) { event.preventDefault(); sayMoved(event.currentTarget.getBoundingClientRect()); return; }
    onClick?.(event);
  };
  const down = (event: ReactPointerEvent<HTMLButtonElement>) => {
    onPointerDown?.(event);
    missed.current = moved();
    const el = event.currentTarget, was = el.getBoundingClientRect();
    // Moved or gone while it was held: the browser sends no click at all, so this says it.
    const done = (up: globalThis.PointerEvent) => {
      window.removeEventListener('pointerup', done, true);
      window.removeEventListener('pointercancel', done, true);
      if (up.type !== 'pointerup' || (el.isConnected && up.target instanceof Node && el.contains(up.target))) return;
      const now = el.getBoundingClientRect();
      if (!el.isConnected || Math.max(Math.abs(now.left - was.left), Math.abs(now.top - was.top)) > FAR_PX) sayMoved({ left: up.clientX, top: up.clientY - 12, bottom: up.clientY + 12 });
    };
    window.addEventListener('pointerup', done, true);
    window.addEventListener('pointercancel', done, true);
  };
  const all = { ...rest, ref: set, onPointerDown: down, onClick: press };
  return bare ? <button type="button" {...all} /> : <Button {...all} variant={variant} size={size} />;
}
