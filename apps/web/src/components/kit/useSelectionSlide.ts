import { useLayoutEffect, useRef, type RefObject } from 'react';
import { slideMark } from './motion';

/** The selection slide for a list whose chosen item `selector` finds inside `box` (the rail's current place, a row of tabs): when
 *  `key` changes, the mark slides from the item chosen before to the one chosen now (slideMark). The first render only remembers. */
export function useSelectionSlide(box: RefObject<HTMLElement | null>, selector: string, key: unknown, ghostClass: string): void {
  const last = useRef<Element | null>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const to = el.querySelector(selector);
    const from = last.current;
    last.current = to;
    if (from && to && from.isConnected) slideMark(el, from, to, ghostClass);
  }, [key]); // only a change of the choice slides
}
