// The kit's motions that CSS alone cannot start (ADR-0024 Amendment B, visual-language.md "Motion"): a selection that slides from where
// it was, a count that settles in when it changes, a finished ring that fills once. Each reads its duration and easing from the motion
// tokens, so the Motion setting and reduced motion (both make the durations 0) stop it, and each moves only transform and opacity
// (the finished ring's stroke is the one exception the ADR names). Nothing here runs in the terminal or on a hot path.

type Duration = 'duration-1' | 'duration-2' | 'duration-3' | 'duration-enter';
type Easing = 'ease-standard' | 'ease-out' | 'ease-spring';

const reduced = () =>
  typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;

/** The token's duration in milliseconds, or 0 when motion is off (reduced motion, the Motion setting, a test without CSS). */
export function motionMs(el: Element, token: Duration): number {
  if (reduced() || typeof getComputedStyle !== 'function') return 0;
  const raw = getComputedStyle(el).getPropertyValue(`--${token}`).trim();
  const n = Number.parseFloat(raw);
  if (!Number.isFinite(n) || n <= 0) return 0;
  return raw.endsWith('ms') ? n : raw.endsWith('s') ? n * 1000 : 0;
}

const easing = (el: Element, token: Easing) =>
  (typeof getComputedStyle === 'function' && getComputedStyle(el).getPropertyValue(`--${token}`).trim()) || 'ease-out';

/** Plays `frames` on `el` with the token's timing; resolves at once (and plays nothing) when motion is off. */
export function play(el: Element, frames: Keyframe[], token: Duration, ease: Easing): Promise<void> {
  const duration = motionMs(el, token);
  if (!duration || typeof (el as HTMLElement).animate !== 'function') return Promise.resolve();
  const a = (el as HTMLElement).animate(frames, { duration, easing: easing(el, ease) });
  return a.finished.then(() => undefined, () => undefined);
}

/** The selection slide (ADR-0024 Amendment B): a ghost of the chosen mark is drawn over `to`, inside `box` (positioned), and moved
 *  there from `from`'s place and size; `box` carries `data-sliding` until the last ghost lands, so its CSS can hide `to`'s own mark
 *  meanwhile. `ghostClass` styles the ghost as the mark. Nothing happens when motion is off or either item has no box. */
export function slideMark(box: HTMLElement, from: Element, to: Element, ghostClass: string): void {
  if (from === to || !motionMs(box, 'duration-2')) return;
  const a = from.getBoundingClientRect();
  const b = to.getBoundingClientRect();
  const o = box.getBoundingClientRect();
  if (!a.width || !b.width || !a.height || !b.height) return;
  const ghost = document.createElement('span');
  ghost.className = ghostClass;
  ghost.setAttribute('aria-hidden', 'true');
  Object.assign(ghost.style, {
    left: `${b.left - o.left - box.clientLeft + box.scrollLeft}px`,
    top: `${b.top - o.top - box.clientTop + box.scrollTop}px`,
    width: `${b.width}px`,
    height: `${b.height}px`,
  });
  // First in the box, so the items, drawn after it, cover it without a z-index of their own (a z-index would cap their tooltips).
  box.prepend(ghost);
  box.dataset.sliding = '';
  const frames = [{ transform: `translate(${a.left - b.left}px, ${a.top - b.top}px) scale(${a.width / b.width}, ${a.height / b.height})` }, { transform: 'none' }];
  void play(ghost, frames, 'duration-2', 'ease-spring').then(() => {
    ghost.remove();
    if (!box.querySelector(`.${ghostClass}`)) delete box.dataset.sliding;
  });
}
