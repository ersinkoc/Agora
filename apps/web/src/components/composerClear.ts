import { useEffect, type RefObject } from 'react';

// t-11614 (F5): the "N things need you" banner sits in the window's bottom-right corner (AttentionLayer), where a composer that reaches
// that corner has its Send button. Each composer drawn says how far up from the window's bottom it reaches when it is under the
// banner's place; the banner stands above the highest of them, through one custom property on the banner itself (`--composer-clear`).
// t-16363: never on the page's root. A property there styles every element of the page anew, and a pick, which takes one composer away and
// draws another, wrote it twice: with 500 agents that was 100 of a pick's 170 ms, and no banner stood at all.
// t-11614 (agent-272's read at 1440): what stands stacked right above a composer in its own footer (the request pinned in an open chat,
// the queue, the plan strip) counts with it, so the banner never lands on a pinned card's right edge either.

/** The banner's place: its width (26rem at most, 1rem from the edge) and how close to the window's bottom a composer must end to be under it. */
const BANNER_W_REM = 26 + 1;
const NEAR_BOTTOM_PX = 96;
const GAP_PX = 8;

type Box = { top: number; bottom: number; right: number };
/** `above`: the boxes stacked over the composer in its footer; each one that reaches the banner's place raises it to its top too. */
export function clearOf(box: Box, view: { width: number; height: number }, rem = 16, above: readonly Box[] = []): number {
  const edge = view.width - BANNER_W_REM * rem;
  const under = box.bottom > view.height - NEAR_BOTTOM_PX && box.right > edge;
  if (!under) return 0;
  const top = Math.min(box.top, ...above.filter((b) => b.right > edge && b.bottom > b.top).map((b) => b.top));
  return Math.max(0, Math.round(view.height - top + GAP_PX));
}

const clears = new Map<symbol, number>();
let banner: HTMLElement | null = null;
function apply() {
  if (!banner) return;
  const most = Math.max(0, ...clears.values());
  if (most > 0) banner.style.setProperty('--composer-clear', `${most}px`); else banner.style.removeProperty('--composer-clear');
}
/** The banner's `ref`: it takes what the composers say as it is put on the page, so its first picture stands clear of them already. */
export function clearedBanner(el: HTMLElement | null): void { banner = el; apply(); }

export function useComposerClear(ref: RefObject<HTMLElement | null>, on = true): void {
  useEffect(() => {
    const el = ref.current;
    if (!el || !on) return;
    const key = Symbol('composer');
    const measure = () => {
      const r = el.getBoundingClientRect();
      // The banner is sized in rem: a larger text size makes it wider.
      const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
      // What comes before the composer in its own footer stands stacked above it (PromptBox: the pinned request, the queue, the plan).
      const siblings = [...(el.parentElement?.children ?? [])];
      const above = siblings.slice(0, siblings.indexOf(el)).map((s) => s.getBoundingClientRect());
      clears.set(key, r.height > 0 ? clearOf(r, { width: window.innerWidth, height: window.innerHeight }, rem, above) : 0);
      apply();
    };
    measure();
    const ro = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(measure);
    ro?.observe(el);
    // A composer can move without resizing (a split opening above it, the sidebar folding): what stands beside it or above it, at every
    // level up to the page, changes size then. Watch those boxes too, and look again when one comes or goes.
    const watch = () => {
      if (!ro) return;
      for (let node: Element | null = el; node && node !== document.body; node = node.parentElement) {
        for (const sibling of node.parentElement?.children ?? []) ro.observe(sibling);
      }
    };
    watch();
    const mo = typeof MutationObserver === 'undefined' ? undefined : new MutationObserver(() => { watch(); measure(); });
    for (let node = el.parentElement; node && node !== document.body; node = node.parentElement) mo?.observe(node, { childList: true });
    window.addEventListener('resize', measure);
    return () => { ro?.disconnect(); mo?.disconnect(); window.removeEventListener('resize', measure); clears.delete(key); apply(); };
  }, [ref, on]);
}
