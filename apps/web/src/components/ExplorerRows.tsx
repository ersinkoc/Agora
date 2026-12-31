import { cloneElement, useLayoutEffect, useRef, useState, type ComponentPropsWithoutRef, type ReactElement } from 'react';
import { forgetSight, keepSight } from './sightKeeper';

export const ROWS_PER_CHUNK = 12;
const NEAR_VIEWPORT = '240px 0px';
const LIST_CLASS = 'm-0 list-none p-0';
/** Beside the parts' own heights (0, 1, …): the first one measured in this look, for the parts not drawn yet. It stays when its part goes. */
const GUESS = -1;

type Heights = ReadonlyMap<number, { rows: number; pixels: number; look: string }>;
/** What lists measured, by a name for each list, kept by their owner so that it outlives them. */
export type MeasuredLists = Map<string, Heights>;

type Rows<T> = {
  items: readonly T[];
  idOf: (item: T) => string;
  renderRow: (item: T) => ReactElement<ComponentPropsWithoutRef<'li'>>;
  current?: string;
  retained?: string | (() => string | undefined);
  kept?: readonly string[];
  /** Keep a visible helper's starter and nearby ancestors mounted across a window boundary. */
  keepWith?: (item: T) => readonly string[];
  /** A tile family is one cell whose height includes its visible agents. */
  sizeOf?: (item: T) => number;
  /** A family uses a whole tile row; ordinary tiles continue on the next row. */
  fullRow?: (item: T) => boolean;
  viewport: HTMLElement | null;
  windowed: boolean;
  /** What the rows are drawn as (view, lines, columns): a height measured in another look says nothing of this one. */
  look?: string;
  /** Rows side by side (the Tiles view): 1, 2 or 3, so a chunk of twelve ends a line. */
  columns?: number;
  /** A list inside another windowed list goes with its chunk. Without this it comes back at the estimate and moves everything below it. */
  measured?: MeasuredLists;
  measuredAs?: string;
};

export function ExplorerRows<T>({ items, idOf, renderRow, current, retained, kept = [], keepWith, sizeOf, fullRow, viewport, windowed, look = '', columns = 1, measured, measuredAs = '' }: Rows<T>) {
  const list = useRef<HTMLUListElement>(null);
  const [near, setNear] = useState<ReadonlySet<number>>(new Set());
  const [focused, setFocused] = useState<string>();
  const [heights, setHeights] = useState<Heights>(() => measured?.get(measuredAs) ?? new Map());
  useLayoutEffect(() => { measured?.set(measuredAs, heights); }, [measured, measuredAs, heights]);
  const cuts = [0];
  let occupied = 0;
  for (let i = 0; i < items.length; i++) {
    const full = !!fullRow?.(items[i]!);
    if (i - cuts.at(-1)! >= ROWS_PER_CHUNK && (occupied === 0 || full)) cuts.push(i);
    occupied = full ? 0 : (occupied + 1) % columns;
  }
  if (items.length) cuts.push(items.length);
  const chunkCount = cuts.length - 1;
  // What was measured of a part that is gone goes with it: other rows may stand there one day.
  useLayoutEffect(() => {
    setHeights(previous => ([...previous.keys()].some(chunk => chunk >= chunkCount) ? new Map([...previous].filter(([chunk]) => chunk < chunkCount)) : previous));
  }, [chunkCount]);

  // The parts not drawn yet take the height that a row had in the first part measured; before that, the look's own estimate. One guess for
  // all, which stays: a better one with each part would move the list, and a glide on its way would end short of where it was going.
  const guess = heights.get(GUESS);
  const rowPixels = guess?.look === look ? guess.pixels / guess.rows : undefined;

  useLayoutEffect(() => {
    if (!viewport || !windowed || !list.current) return;
    // Its own only: a list drawn inside one of its rows counts its parts from 0 too.
    const spacers = list.current.querySelectorAll<HTMLLIElement>(':scope > [data-explorer-spacer]');
    const self = {};
    const visibility = new IntersectionObserver(entries => {
      const seen = entries.map(entry => [Number((entry.target as HTMLLIElement).dataset.explorerSpacer), entry.isIntersecting] as const);
      keepSight(viewport, self, () => setNear(previous => {
        const next = new Set(previous);
        let changed = false;
        for (const [chunk, inSight] of seen) {
          if (inSight === next.has(chunk)) continue;
          if (inSight) next.add(chunk);
          else next.delete(chunk);
          changed = true;
        }
        return changed ? next : previous;
      }));
    }, { root: viewport, rootMargin: NEAR_VIEWPORT });
    const sizes = new ResizeObserver(entries => {
      const seen: [number, { rows: number; pixels: number; look: string }][] = [];
      for (const entry of entries) {
        const { explorerSpacer, windowRows, windowVisible } = (entry.target as HTMLLIElement).dataset;
        const pixels = entry.contentRect.height;
        if (windowVisible === 'true' && pixels > 0) seen.push([Number(explorerSpacer), { rows: Number(windowRows), pixels, look }]);
      }
      if (seen.length === 0) return;
      keepSight(viewport, self, () => setHeights(previous => {
        const next = new Map(previous);
        let changed = false;
        for (const [chunk, part] of seen) {
          const known = next.get(chunk);
          if (known?.rows === part.rows && known.pixels === part.pixels && known.look === look) continue;
          next.set(chunk, part);
          changed = true;
        }
        if (next.get(GUESS)?.look !== look) { next.set(GUESS, seen[0]![1]); changed = true; }
        return changed ? next : previous;
      }));
    });
    for (const spacer of spacers) {
      visibility.observe(spacer);
      sizes.observe(spacer);
    }
    return () => {
      visibility.disconnect();
      sizes.disconnect();
      forgetSight(viewport, self);
    };
  }, [chunkCount, viewport, windowed, columns, look]);

  const children: ReactElement[] = [];
  const pinned = new Set([current, typeof retained === 'function' ? retained() : retained, focused, ...kept].filter((id): id is string => !!id));
  if (keepWith) {
    let chunk = 0;
    for (let i = 0; i < items.length; i++) {
      if (i >= cuts[chunk + 1]!) chunk++;
      const item = items[i]!;
      if (near.has(chunk) || pinned.has(idOf(item))) for (const id of keepWith(item)) pinned.add(id);
    }
  }
  let gridRow = 1;
  // Each row is keyed in the same list even when earlier updates move it across a chunk boundary.
  // Spacer items span those grid rows, keeping the observer's area and the list height while the rows are absent.
  for (let chunk = 0; chunk < chunkCount; chunk++) {
    const start = cuts[chunk]!;
    const batch = items.slice(start, cuts[chunk + 1]!);
    const mounted = !windowed || near.has(chunk) || batch.some(item => {
      const id = idOf(item);
      return pinned.has(id);
    });
    const firstGridRow = gridRow;
    const positions: { row: number; column: number; full: boolean }[] = [];
    const sizes: number[] = [];
    let rowIndex = 0, column = 0;
    for (const item of batch) {
      const full = !!fullRow?.(item);
      if (full && column > 0) { rowIndex++; column = 0; }
      positions.push({ row: rowIndex, column: column + 1, full });
      sizes[rowIndex] = Math.max(sizes[rowIndex] ?? 0, sizeOf?.(item) ?? 1);
      if (full || ++column === columns) { rowIndex++; column = 0; }
    }
    const gridRows = rowIndex + (column > 0 ? 1 : 0);
    const lines = sizes.reduce((sum, size) => sum + size, 0);
    const span = mounted ? gridRows : 1;
    gridRow += span;
    if (windowed) {
      const known = heights.get(chunk);
      const estimate = rowPixels === undefined ? `calc(${lines} * var(--explorer-row-size))` : Math.round(lines * rowPixels);
      children.push(<li key={`spacer:${chunk}`} role="presentation" aria-hidden="true" className="pointer-events-none"
        data-explorer-spacer={chunk} data-window-rows={lines} data-window-visible={mounted}
        style={{ gridRow: `${firstGridRow} / span ${span}`, gridColumn: '1 / -1',
          minBlockSize: mounted ? 0 : known?.rows === lines && known.look === look ? known.pixels : estimate }} />);
    }
    if (!mounted) continue;
    for (const [offset, item] of batch.entries()) {
      const id = idOf(item);
      const position = start + offset + 1;
      const element = renderRow(item);
      const placement = positions[offset]!;
      children.push(cloneElement(element, {
        key: `row:${id}`,
        'aria-posinset': position,
        'aria-setsize': items.length,
        style: { ...element.props.style, ...(windowed || columns > 1 ? { gridRow: firstGridRow + placement.row, gridColumn: placement.full ? '1 / -1' : placement.column } : {}) },
        onFocusCapture: () => setFocused(id),
        onBlurCapture: event => {
          if (!event.currentTarget.contains(event.relatedTarget)) {
            setFocused(previous => previous === id ? undefined : previous);
          }
        },
      }));
    }
  }
  if (items.length === 0) return null;
  return <ul ref={list} role="list" className={windowed || columns > 1 ? `${LIST_CLASS} grid grid-cols-1` : LIST_CLASS} data-columns={columns > 1 ? columns : undefined}
    style={columns > 1 ? { gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))` } : undefined}>{children}</ul>;
}
