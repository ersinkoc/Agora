import { useEffect, type RefObject } from 'react';

// t-11614 (F5): the "N things need you" banner sits in the window's bottom-right corner (AttentionLayer), where a composer that reaches
// that corner has its Send button. Each composer drawn says how far up from the window's bottom it reaches when it is under the
// banner's place; the banner stands above the highest of them, through one custom property on the page (`--composer-clear`).

/** The banner's place: its width (26rem at most, 1rem from the edge) and how close to the window's bottom a composer must end to be under it. */
const BANNER_W_REM = 26 + 1;
const NEAR_BOTTOM_PX = 96;
const GAP_PX = 8;

export function clearOf(box: { top: number; bottom: number; right: number }, view: { width: number; height: number }, rem = 16): number {
  const under = box.bottom > view.height - NEAR_BOTTOM_PX && box.right > view.width - BANNER_W_REM * rem;
  return under ? Math.max(0, Math.round(view.height - box.top + GAP_PX)) : 0;
}

const clears = new Map<symbol, number>();
function apply() {
  const most = Math.max(0, ...clears.values());
  const style = document.documentElement.style;
  if (most > 0) style.setProperty('--composer-clear', `${most}px`); else style.removeProperty('--composer-clear');
}

export function useComposerClear(ref: RefObject<HTMLElement | null>, on = true): void {
  useEffect(() => {
    const el = ref.current;
    if (!el || !on) return;
    const key = Symbol('composer');
    const measure = () => {
      const r = el.getBoundingClientRect();
      // The banner is sized in rem: a larger text size makes it wider.
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
      clears.set(key, r.height > 0 ? clearOf(r, { width: window.innerWidth, height: window.innerHeight }, rem) : 0);
      apply();
    };
    measure();
    const ro = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(measure);
    ro?.observe(el);
    window.addEventListener('resize', measure);
    return () => { ro?.disconnect(); window.removeEventListener('resize', measure); clears.delete(key); apply(); };
  }, [ref, on]);
}
