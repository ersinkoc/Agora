import { useLayoutEffect } from 'react';

// What the page's root has to know is there. A rule that asks it with `:root:has(...)` makes the browser style the whole page anew at
// every element that comes or goes anywhere, so with 500 agents picking one took twice as long (t-17659). The part says it itself.
export type RootMark = 'phone' | 'shell' | 'attention-banner';

const held = new Map<RootMark, number>();

/** While `on`, the root carries `data-has-<mark>`: from the same commit that draws the part, so before it is painted, until the last one goes. */
export function useRootMark(mark: RootMark, on = true): void {
  useLayoutEffect(() => {
    if (!on) return;
    const count = (by: number) => {
      const now = (held.get(mark) ?? 0) + by;
      held.set(mark, now);
      if (now === (by > 0 ? 1 : 0)) document.documentElement.toggleAttribute(`data-has-${mark}`, now > 0);
    };
    count(1);
    return () => count(-1);
  }, [mark, on]);
}
