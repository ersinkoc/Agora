// The top bar's right side folds into More (⋯) by fit, not by a window width (white/agent-85's freeze finding on 0.3.60, agent-191). What
// the end group holds changes on its own: the link chip ("Offline") and its Retry, the Windows app's three window buttons, Lock, Preview.
// So the group is measured. It folds in three steps, each only when the one before does not fit:
//   1. the wide part (Tools and the theme) goes into More;
//   2. the top bar's Retry goes too (More offers it, and the Agents list's offline card keeps its own);
//   3. the items with a short form take it: the link chip becomes a dot and Lock its icon, and the group's gaps narrow (white/agent-85's
//      WebView2 check at 150 %, where the chip lay over the search at 1280 px even at step 2). Their words stay the tooltip and the
//      accessible name. It is the last step, so its own need is never weighed: the steps before are, at the gap they have.
// More itself is always there (t-4268: it holds Preview and Layout), so it counts at every level.
// A step comes back only with TOP_FIT_SLACK to spare, so the bar does not flicker at the edge. Nothing in the group may overlap.
import { createContext, useLayoutEffect, useRef, useState, type RefObject } from 'react';

/** The room to spare before a fold step opens again, in CSS px. */
export const TOP_FIT_SLACK = 24;
/** More's own width before it was ever shown (an icon button and its margins), in CSS px. */
const MORE_GUESS = 32;
/** The link chip's dot at step 3, in CSS px: `.shell-top__dot`'s width in shell.css. */
export const TOP_DOT = 8;

export type FoldLevel = 0 | 1 | 2 | 3;
/** One item of the end group as measured: its own width in full (what its content asks, with its margins, its words shown) and what it
 *  is. `drop`: what step 2 folds (marked `shell-top__drop`). `cut`: what step 3 takes off it (its words, `shell-top__label`, less the
 *  dot it shows instead). */
export interface TopItem { width: number; kind: 'wide' | 'more' | 'drop' | 'other'; cut?: number }
/** The last widths of the parts a fold hides, as measured while they were shown. */
export interface TopWidths { wide: number; more: number; drop: number }

/** What the group takes at a fold level: the items always shown, the parts that level shows (at their measured width, or the last one
 *  when hidden now), and the gaps between them. */
export function needAt(level: FoldLevel, items: readonly TopItem[], gap: number, last: TopWidths): number {
  const width = (kind: 'wide' | 'more' | 'drop') => {
    const shown = items.filter((i) => i.kind === kind);
    return shown.length ? shown.reduce((s, i) => s + i.width, 0) : kind === 'more' ? last.more || MORE_GUESS : last[kind];
  };
  const widths = items.filter((i) => i.kind === 'other').map((i) => i.width - (level === 3 ? i.cut ?? 0 : 0));
  if (level === 0) widths.push(width('wide'));
  widths.push(width('more'));
  if (level < 2) widths.push(width('drop'));
  const parts = widths.filter((w) => w > 0);
  return parts.reduce((s, w) => s + w, 0) + gap * Math.max(0, parts.length - 1);
}

/** The fold level next: the first that fits, where a level below the current one needs the slack to spare. No room known (no layout yet):
 *  as it was. When even the last does not fit, the last. */
export function foldLevel(was: FoldLevel, items: readonly TopItem[], gap: number, last: TopWidths, room: number): FoldLevel {
  if (room <= 0) return was;
  for (const level of [0, 1, 2] as const) {
    if (needAt(level, items, gap, last) + (level < was ? TOP_FIT_SLACK : 0) <= room) return level;
  }
  return 3;
}

const kindOf = (e: Element): TopItem['kind'] =>
  e.classList.contains('shell-top__wide') ? 'wide' : e.classList.contains('shell-top__more') ? 'more' : e.classList.contains('shell-top__drop') ? 'drop' : 'other';

/** The fold level, for what the end group holds (More offers Retry from level 2). */
export const TopFold = createContext<FoldLevel>(0);

/** The end group's ref and its fold level. It measures when something in the group changed (an item came or went, a
 *  text, the fold) and when its size changes. `down`: the
 *  link is not live. While it retries, the link flips connecting ↔ offline about every 1.4 s and Retry is gone for a moment each time; its
 *  last width stays, so the fold does not open and close with each retry (mac/agent-67, the 0.3.60 freeze). */
export function useTopFit(down = false): [RefObject<HTMLDivElement | null>, FoldLevel] {
  const ref = useRef<HTMLDivElement>(null);
  const [level, setLevel] = useState<FoldLevel>(0);
  const last = useRef<TopWidths>({ wide: 0, more: 0, drop: 0 });
  // The group's gap at steps 0 to 2: step 3 narrows it, and the steps before are weighed at their own (no flicker between 2 and 3).
  const wideGap = useRef(0);
  const measure = useRef(() => {});
  // What the last measure saw, read without layout (classes, text, the fold): a window render that changed none of it reads no layout
  // (agent-113's N3). A change of room comes through the ResizeObserver, which measures whatever this says.
  const seen = useRef('');
  const signature = (el: HTMLElement) => `${level}|${down}|${Array.from(el.children, (c) => `${c.className}:${c.childElementCount}:${c.textContent}`).join('/')}`;
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const now = signature(el);
    if (now === seen.current) return;
    seen.current = now;
    measure.current();
  });
  measure.current = () => {
    const el = ref.current;
    if (!el || typeof getComputedStyle !== 'function') return;
    const items: TopItem[] = [];
    for (const child of Array.from(el.children)) {
      const style = getComputedStyle(child);
      if (style.display === 'none') continue;
      const kind = kindOf(child);
      // A word step 3 hides is squeezed to nothing, not removed, so its width is still there to read (scrollWidth): while folded, the
      // item's full width is what it takes now plus that.
      const words = Array.from(child.querySelectorAll('.shell-top__label'), (w) => w.scrollWidth).reduce((s, w) => s + w, 0);
      const cut = Math.max(0, words - TOP_DOT * child.querySelectorAll('.shell-top__dot').length);
      const now = Math.max(child.scrollWidth, child.getBoundingClientRect().width) + (parseFloat(style.marginLeft) || 0) + (parseFloat(style.marginRight) || 0);
      items.push(cut ? { width: level === 3 ? now + cut : now, kind, cut } : { width: now, kind });
    }
    for (const kind of ['wide', 'more', 'drop'] as const) {
      const shown = items.filter((i) => i.kind === kind);
      if (shown.length) last.current[kind] = shown.reduce((s, i) => s + i.width, 0);
    }
    // A Retry that is gone because the link is back leaves no width behind for the next time.
    if (!down && !el.querySelector('.shell-top__drop')) last.current.drop = 0;
    const gapNow = parseFloat(getComputedStyle(el).columnGap) || 0;
    if (level < 3) wideGap.current = gapNow;
    const gap = level < 3 ? gapNow : wideGap.current;
    setLevel((was) => foldLevel(was, items, gap, last.current, el.clientWidth));
  };
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const seen = new ResizeObserver(() => measure.current());
    seen.observe(el);
    return () => seen.disconnect();
  }, []);
  return [ref, level];
}
