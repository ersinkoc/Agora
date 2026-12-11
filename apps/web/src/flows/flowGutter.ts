// t-6175 (ADR-0169 phase (b), docs/ux/flows.md "Editing a flow"): where the flow editor draws its edges beside the steps list. A step's
// place in the order is all its layout is, so the drawing is derived: an edge to the next step is the list itself and is not drawn, and so
// is an edge to a Take (the next task); a forward edge that skips steps is an arc in the right gutter, a loop one in the left gutter with its
// cap. Arcs that overlap get lanes further out, the shorter inside. Pure: no I/O, no DOM.
import { isBackEdge, loopMax, type Flow } from './flow';
import { edgeAt, edgeKeysOf, type EdgePath } from './flowEdit';

export interface Arc {
  from: number;
  to: number;
  path: EdgePath;
  side: 'left' | 'right';
  /** 0 nearest the list. */
  lane: number;
  /** For a loop: how many times it may be taken. */
  cap?: number;
  /** A branch's failed way (drawn dashed, beside its colour), or its passed way. */
  way?: 'passed' | 'failed';
}

/** The most lanes a gutter has; arcs past it share the outermost. */
export const LANES = 4;

export function arcsOf(flow: Flow): Arc[] {
  const raw: Omit<Arc, 'lane'>[] = [];
  flow.steps.forEach((step, from) => {
    for (const key of edgeKeysOf(step)) {
      for (const path of [key, `${key}.exhausted`] as EdgePath[]) {
        const edge = edgeAt(step, path);
        if (!edge) continue;
        const back = isBackEdge(flow, from, edge);
        if (!back && (edge.to === from + 1 || flow.steps[edge.to]?.kind === 'take')) continue;
        raw.push({
          from, to: edge.to, path, side: back ? 'left' : 'right',
          ...(back ? { cap: loopMax(edge) } : {}),
          ...(step.kind === 'branch' && !path.includes('.') ? { way: key === 'if_true' ? 'passed' as const : 'failed' as const } : {}),
        });
      }
    }
  });
  // Shortest first, each in the first lane no overlapping arc of its side holds.
  const span = (a: { from: number; to: number }) => [Math.min(a.from, a.to), Math.max(a.from, a.to)] as const;
  const order = raw.map((a, i) => i).sort((x, y) => {
    const [a0, a1] = span(raw[x]!), [b0, b1] = span(raw[y]!);
    return a1 - a0 - (b1 - b0) || a0 - b0;
  });
  const lanes: number[] = new Array<number>(raw.length).fill(0);
  order.forEach((i, n) => {
    const [lo, hi] = span(raw[i]!);
    const used = new Set(order.slice(0, n).filter((j) => {
      if (raw[j]!.side !== raw[i]!.side) return false;
      const [a, b] = span(raw[j]!);
      return a <= hi && lo <= b;
    }).map((j) => lanes[j]!));
    let lane = 0;
    while (used.has(lane) && lane < LANES - 1) lane++;
    lanes[i] = lane;
  });
  return raw.map((a, i) => ({ ...a, lane: lanes[i]! }));
}

/** The SVG path of an arc between two rows' middles (`y1`, `y2`), leaving the list at `x0` and running along `x`. */
export function arcPath(x0: number, x: number, y1: number, y2: number): string {
  // A step that goes back to itself: a small loop on its own row.
  if (y1 === y2) { y1 -= 5; y2 += 5; }
  const r = Math.min(6, Math.abs(y2 - y1) / 2);
  const dy = y2 > y1 ? r : -r;
  return `M ${x0} ${y1} Q ${x} ${y1} ${x} ${y1 + dy} L ${x} ${y2 - dy} Q ${x} ${y2} ${x0} ${y2}`;
}

/** The arrowhead where an arc meets its target's row at (`x`, `y`), pointing into the list (rightwards from the left gutter). */
export function arrowPath(x: number, y: number, fromLeft: boolean): string {
  const d = fromLeft ? -4 : 4;
  return `M ${x} ${y} L ${x + d} ${y - 3} L ${x + d} ${y + 3} Z`;
}

/** Where a row dragged from `from` lands, as `moveStep`'s `to`: before the first other row whose middle is below `y`. `mids` are every
 *  row's middle, in order, in the same coordinates as `y`. */
export function slotAt(mids: readonly number[], from: number, y: number): number {
  let to = 0;
  mids.forEach((m, i) => { if (i !== from && m < y) to++; });
  return to;
}

/** The row under `y` (each row's `[top, bottom)`), or the nearest one. */
export function rowAt(rows: readonly (readonly [number, number])[], y: number): number | undefined {
  if (rows.length === 0) return undefined;
  const i = rows.findIndex(([top, bottom]) => y >= top && y < bottom);
  if (i >= 0) return i;
  return y < rows[0]![0] ? 0 : rows.length - 1;
}
