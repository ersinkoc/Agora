import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { Icon, type IconName } from '../Icon';
import { useSelectionSlide } from './useSelectionSlide';

// The tab bar of a thing's detail (ADR-0024 Amendment C, rule 2): one row of sections under the detail's head, Overview first and Settings
// last, pushed to the row's end. Each section has its own address (rule 5), so a tab is a link to it (`href`) and the current one is
// `aria-current="page"`: Back and a new tab work as for any link, and a screen reader hears a navigation, not a tab panel. Without `href`
// a tab is a button (`onSelect`), for a detail whose sections have no address yet. The row never folds a tab into a More menu: it scrolls
// sideways, with a fade at the edge that has more (and there, for a mouse, an arrow that scrolls it: t-19127), and the current tab is scrolled into view and kept there until the person scrolls the row. The accent underline slides from the old
// tab to the new one (the selection slide). `attrs` gives each tab the data attributes a place's tests already find it by.
export interface DetailTab<T extends string = string> {
  id: T;
  label: ReactNode;
  /** An icon before the label, decorative. */
  icon?: IconName;
  /** A count after the label (Changes 3); 0 or undefined shows none. */
  count?: number;
  /** Where the section lives (`#/projects/<id>/tasks`). */
  href?: string;
  /** The section is Settings: it goes last, at the row's end. */
  settings?: boolean;
}

// A partly visible tab can be entirely inside the fade. Move only the row, leaving the page in place.
// Use the physical edges in either direction. At the ends the browser clamps the scroll and the fade goes away.
function reveal(row: HTMLElement, target: Element | null) {
  if (!target || row.scrollWidth <= row.clientWidth) return;
  const tab = target.getBoundingClientRect();
  const box = row.getBoundingClientRect();
  const inset = Math.min(parseFloat(getComputedStyle(row).scrollPaddingInlineStart) || 0, Math.max(0, (box.width - tab.width) / 2));
  if (tab.right > box.right - inset) row.scrollLeft += Math.ceil(tab.right - box.right + inset);
  else if (tab.left < box.left + inset) row.scrollLeft += Math.floor(tab.left - box.left - inset);
}

export function DetailTabs<T extends string>({ tabs, current, label, onSelect, attrs }: {
  tabs: readonly DetailTab<T>[]; current: T; label: string; onSelect?: (id: T) => void;
  attrs?: (id: T) => Record<`data-${string}`, string>;
}) {
  const row = useRef<HTMLElement>(null);
  const [edges, setEdges] = useState({ start: false, end: false });
  // Settings last, whatever order the place lists them in (rule 2); the others keep theirs.
  const shown = [...tabs.filter((tab) => !tab.settings), ...tabs.filter((tab) => tab.settings)];
  const ids = shown.map((tab) => tab.id).join(' ');
  useSelectionSlide(row, '[aria-current="page"]', current, 'kit-tabs__ghost');
  const measure = () => {
    const el = row.current;
    if (!el) return;
    // In a right-to-left page scrollLeft runs from 0 down to minus the overflow.
    const from = Math.abs(el.scrollLeft);
    const more = el.scrollWidth - el.clientWidth;
    const start = from > 1;
    const end = from < more - 1;
    setEdges((was) => (was.start === start && was.end === end ? was : { start, end }));
  };
  // Where the row stood after it was last scrolled to the current tab: a row found elsewhere was scrolled by the person.
  const placed = useRef(0);
  useLayoutEffect(() => {
    const el = row.current;
    if (el) reveal(el, el.querySelector('[aria-current="page"]'));
    placed.current = el?.scrollLeft ?? 0;
    measure();
  }, [current, tabs.length]); // eslint-disable-line react-hooks/exhaustive-deps -- measured again on scroll and resize
  useLayoutEffect(() => {
    const el = row.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    // A tab grows after the scroll above when the window's font arrives late or its count does, and the row can get narrower: the current
    // tab was then cut at the edge (t-12865). It is brought back into sight, unless the person scrolled the row meanwhile. Only the row
    // moves, never the page around it, so not with scrollIntoView.
    const watch = new ResizeObserver(() => {
      const left = el.scrollLeft;
      // Tabs that shrink make the browser move the row back to its new end: that was not the person.
      const end = Math.abs(Math.abs(left) - (el.scrollWidth - el.clientWidth)) <= 1;
      const pushed = end && Math.abs(left) < Math.abs(placed.current);
      if (Math.abs(left - placed.current) <= 1 || pushed) {
        reveal(el, el.querySelector('[aria-current="page"]'));
        placed.current = el.scrollLeft;
      }
      measure();
    });
    watch.observe(el);
    for (const tab of el.querySelectorAll('.kit-tabs__tab')) watch.observe(tab);
    return () => watch.disconnect();
  }, [ids]); // eslint-disable-line react-hooks/exhaustive-deps -- one observer for a set of tabs
  // For a mouse only: a finger swipes, and the keyboard and a screen reader go from tab to tab, which brings each into sight.
  const arrow = (to: 'start' | 'end') => <button key={`more-${to}`} type="button" tabIndex={-1} aria-hidden className={`kit-tabs__more kit-tabs__more--${to}`}
    data-tabs-more={to} onMouseDown={(event) => event.preventDefault()} onClick={() => {
      const el = row.current;
      if (!el) return;
      const ahead = (to === 'end') === (getComputedStyle(el).direction !== 'rtl') ? 1 : -1;
      el.scrollBy({ left: ahead * el.clientWidth * 0.7, behavior: matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
    }}><Icon name="chevron" className={`size-4 ${to === 'end' ? 'rtl:-scale-x-100' : '-scale-x-100 rtl:scale-x-100'}`} /></button>;
  return (
    <nav ref={row} className="kit-tabs" aria-label={label} onScroll={measure}
      onFocus={(event) => { if (event.target.matches(':focus-visible')) reveal(event.currentTarget, event.target); }} data-fade-start={edges.start || undefined} data-fade-end={edges.end || undefined}>
      {edges.start && arrow('start')}
      {shown.map((tab) => {
        const on = tab.id === current;
        const inner = <>{tab.icon && <Icon name={tab.icon} />}{tab.label}{tab.count ? <span className="kit-tabs__count">{tab.count}</span> : null}</>;
        const common = {
          className: `kit-tabs__tab${tab.settings ? ' kit-tabs__tab--settings' : ''}`,
          'aria-current': on ? ('page' as const) : undefined,
          'data-tab': tab.id,
          ...attrs?.(tab.id),
        };
        return tab.href
          ? <a key={tab.id} {...common} href={tab.href} onClick={onSelect ? () => onSelect(tab.id) : undefined}>{inner}</a>
          : <button key={tab.id} {...common} type="button" onClick={() => onSelect?.(tab.id)}>{inner}</button>;
      })}
      {edges.end && arrow('end')}
    </nav>
  );
}
