import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { useSelectionSlide } from './useSelectionSlide';

// The tab bar of a thing's detail (ADR-0024 Amendment C, rule 2): one row of sections under the detail's head, Overview first and Settings
// last, pushed to the row's end. Each section has its own address (rule 5), so a tab is a link to it (`href`) and the current one is
// `aria-current="page"`: Back and a new tab work as for any link, and a screen reader hears a navigation, not a tab panel. Without `href`
// a tab is a button (`onSelect`), for a detail whose sections have no address yet. The row never folds a tab into a More menu: it scrolls
// sideways, with a fade at the edge that has more, and the current tab is scrolled into view. The accent underline slides from the old
// tab to the new one (the selection slide). `attrs` gives each tab the data attributes a place's tests already find it by.
export interface DetailTab<T extends string = string> {
  id: T;
  label: ReactNode;
  /** A count after the label (Changes 3); 0 or undefined shows none. */
  count?: number;
  /** Where the section lives (`#/projects/<id>/tasks`). */
  href?: string;
  /** The section is Settings: it goes last, at the row's end. */
  settings?: boolean;
}

export function DetailTabs<T extends string>({ tabs, current, label, onSelect, attrs }: {
  tabs: readonly DetailTab<T>[]; current: T; label: string; onSelect?: (id: T) => void;
  attrs?: (id: T) => Record<`data-${string}`, string>;
}) {
  const row = useRef<HTMLElement>(null);
  const [edges, setEdges] = useState({ start: false, end: false });
  // Settings last, whatever order the place lists them in (rule 2); the others keep theirs.
  const shown = [...tabs.filter((tab) => !tab.settings), ...tabs.filter((tab) => tab.settings)];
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
  useLayoutEffect(() => {
    const el = row.current;
    el?.querySelector<HTMLElement>('[aria-current="page"]')?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
    measure();
  }, [current, tabs.length]); // eslint-disable-line react-hooks/exhaustive-deps -- measured again on scroll and resize
  useLayoutEffect(() => {
    const el = row.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => watch.disconnect();
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- one observer for the row's life
  return (
    <nav ref={row} className="kit-tabs" aria-label={label} onScroll={measure} data-fade-start={edges.start || undefined} data-fade-end={edges.end || undefined}>
      {shown.map((tab) => {
        const on = tab.id === current;
        const inner = <>{tab.label}{tab.count ? <span className="kit-tabs__count">{tab.count}</span> : null}</>;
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
    </nav>
  );
}
