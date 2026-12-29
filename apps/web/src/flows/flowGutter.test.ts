import { describe, expect, it } from 'vitest';
import type { Flow } from './flow';
import { connect, setEdge, type Edited } from './flowEdit';
import { arcPath, arcsOf, arrowPath, capYPositions, rowAt, slotAt } from './flowGutter';
import { readFlow } from './flowRead';
import { LEAD_DEV_REVIEW_TOML } from './flowTemplate';

const ok = (e: Edited | ReturnType<typeof readFlow>): Flow => {
  if (!e.ok) throw new Error(JSON.stringify(e.error));
  return e.flow;
};
// 0 take, 1 give-developer, 2 wait-developer, 3 tests, 4 tests-passed, 5 give-reviewer, 6 wait-reviewer, 7 review, 8 tell-leader
// The shipped file without its `returned` way (t-17355), so that the drawings below add their own.
const TEMPLATE = ok(readFlow(new TextEncoder().encode(LEAD_DEV_REVIEW_TOML.replace(/returned = [^\n]*\n/, ''))));

describe('flowGutter (t-6175)', () => {
  it('draws only what the list does not say: a loop on the left with its cap, a skip on the right', () => {
    // The template: every edge goes to the next step or to a Take, but the failed tests' loop back to the developer.
    expect(arcsOf(TEMPLATE)).toEqual([{ from: 4, to: 1, path: 'if_false', side: 'left', lane: 0, cap: 3, way: 'failed' }]);
    // A wait given back goes again (at most 3 times), then past the tests; run out, it goes further. A review returned goes back twice.
    let flow = ok(connect(TEMPLATE, 2, 'given_back', 1));
    flow = ok(connect(flow, 2, 'given_back.exhausted', 5));
    flow = ok(connect({ ...flow, steps: flow.steps.map((s, i) => (i === 2 && s.kind === 'wait' ? { ...s, seconds: 600 } : s)) }, 2, 'timeout', 6));
    flow = ok(setEdge(ok(connect(flow, 7, 'returned', 1)), 7, 'returned', { max: 2 }));
    // Overlapping arcs of a side take lanes further out, the shorter inside.
    expect(arcsOf(flow)).toEqual([
      { from: 2, to: 1, path: 'given_back', side: 'left', lane: 0, cap: 3 },
      { from: 2, to: 5, path: 'given_back.exhausted', side: 'right', lane: 0 },
      { from: 2, to: 6, path: 'timeout', side: 'right', lane: 1 },
      { from: 4, to: 1, path: 'if_false', side: 'left', lane: 1, cap: 3, way: 'failed' },
      { from: 7, to: 1, path: 'returned', side: 'left', lane: 2, cap: 2 },
    ]);
    // A way out to the very next step is the list itself: not drawn.
    expect(arcsOf(ok(connect(ok(connect(TEMPLATE, 7, 'returned', 1)), 7, 'returned.exhausted', 8))).map((a) => a.path)).toEqual(['if_false', 'returned']);
  });

  it('draws a step that goes back to itself on its own row', () => {
    expect(arcsOf(ok(connect(TEMPLATE, 2, 'given_back', 2)))).toContainEqual({ from: 2, to: 2, path: 'given_back', side: 'left', lane: 0, cap: 3 });
  });

  it('paths an arc between two rows and an arrowhead pointing into the list', () => {
    expect(arcPath(30, 23, 100, 20)).toBe('M 30 100 Q 23 100 23 94 L 23 26 Q 23 20 30 20');
    // A step that goes to itself: a small loop on its own row.
    expect(arcPath(30, 23, 50, 50)).toBe('M 30 45 Q 23 45 23 50 L 23 50 Q 23 55 30 55');
    expect(arrowPath(30, 20, true)).toBe('M 30 20 L 26 17 L 26 23 Z');
    expect(arrowPath(200, 20, false)).toBe('M 200 20 L 204 17 L 204 23 Z');
  });

  it('lands a dragged row before the first other row below the pointer, and finds the row under it', () => {
    const mids = [20, 60, 100, 140];
    expect(slotAt(mids, 1, 0)).toBe(0);
    expect(slotAt(mids, 1, 50)).toBe(1); // its own place
    expect(slotAt(mids, 1, 110)).toBe(2); // past row 2: after it
    expect(slotAt(mids, 1, 500)).toBe(3); // the end
    expect(slotAt(mids, 3, 30)).toBe(1);
    const rows = [[0, 40], [40, 80], [80, 120]] as const;
    expect(rowAt(rows, 45)).toBe(1);
    expect(rowAt(rows, -5)).toBe(0);
    expect(rowAt(rows, 999)).toBe(2);
    expect(rowAt([], 10)).toBeUndefined();
  });

  it('separates overlapping loop cap labels on the same gutter side (t-6976)', () => {
    // Two overlapping back-edges to step 1 (as in the 12-step draft where two branches loop back to Give developer).
    const arcs = [
      { from: 4, to: 1, path: 'if_false' as const, side: 'left' as const, lane: 0, cap: 3, way: 'failed' as const },
      { from: 6, to: 1, path: 'if_false' as const, side: 'left' as const, lane: 1, cap: 3, way: 'failed' as const },
    ];
    // Close midpoints (both near y=85..93) must be pushed apart by at least 16 px.
    const ys = [20, 60, 80, 100, 110, 118, 126];
    const capYs = capYPositions(arcs, ys, 16);
    expect(capYs[0]).toBeDefined();
    expect(capYs[1]).toBeDefined();
    expect(Math.abs(capYs[1]! - capYs[0]!)).toBeGreaterThanOrEqual(16);
  });
});
