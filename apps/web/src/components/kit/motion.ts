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
