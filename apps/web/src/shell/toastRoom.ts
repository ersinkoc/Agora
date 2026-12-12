import { useLayoutEffect, type RefObject } from 'react';

/** The CSS variable the window's toasts (`.updated-notice`: Updated, a new release, Copy refused) keep clear of: the width of the shell's
 *  right column, its 44 px rail closed or the details panel open (t-6494). The toasts are drawn outside the shell, so they cannot read the
 *  column's own `--shell-end-w`; without the shell (the phone, the classic window) the variable is unset and they keep their 1 rem. */
export const TOAST_END = '--toast-end';

/** Keeps `--toast-end` on the page at the width of the element `ref` holds while `on` (it is drawn then), and takes it away after. */
export function useToastRoom(ref: RefObject<HTMLElement | null>, on: boolean): void {
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const root = document.documentElement;
    const set = () => root.style.setProperty(TOAST_END, `${Math.round(el.getBoundingClientRect().width)}px`);
    set();
    const seen = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(set);
    seen?.observe(el);
    return () => { seen?.disconnect(); root.style.removeProperty(TOAST_END); };
  }, [ref, on]);
}
