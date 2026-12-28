import { useLayoutEffect, useRef, useState } from 'react';

// Only add a keyboard stop while the content actually needs scrolling. The box can
// keep its size when a quota arrives or a project changes, so watch the children too.
export function useScrollFocus<T extends HTMLElement>(enabled = true) {
  const ref = useRef<T>(null);
  const [overflow, setOverflow] = useState(false);
  useLayoutEffect(() => {
    const box = ref.current;
    if (!enabled || !box || typeof ResizeObserver === 'undefined') return;
    const measure = () => setOverflow(box.scrollHeight > box.clientHeight);
    const sizes = new ResizeObserver(measure);
    const observe = () => {
      sizes.disconnect();
      sizes.observe(box);
      for (const child of box.children) sizes.observe(child);
      measure();
    };
    const changes = new MutationObserver(observe);
    changes.observe(box, { childList: true });
    observe();
    return () => { sizes.disconnect(); changes.disconnect(); };
  }, [enabled]);
  return { ref, tabIndex: enabled && overflow ? 0 : undefined };
}
