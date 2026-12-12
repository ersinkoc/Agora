import { describe, expect, it } from 'vitest';
import { BENCH_LIMIT, BENCH_TABLE_DEPTH, benchAgents, benchLayout } from './bench';
import { benchArea, floorObstacles, meetingTable, sofa } from './floorPlan';
import { DOT_PARTS } from './crowdDots';

const agents = (n: number) => Array.from({ length: n }, (_, i) => ({ id: `a${i}` }));

describe('a full floor seats the rest at a hot-desk bench (t-6313 step 9)', () => {
  it('takes the agents without a desk, in the floor order, up to its limit', () => {
    const nine = agents(9);
    expect(benchAgents(nine, nine)).toEqual([]);
    const thirty = agents(30);
    // A pinned agent (here a28) has a desk, so the bench takes the others.
    const desks = [...thirty.slice(0, 8), thirty[28]!];
    const bench = benchAgents(thirty, desks);
    expect(bench.map((a) => a.id)).toEqual(thirty.filter((a) => !desks.includes(a)).map((a) => a.id));
    expect(bench).toHaveLength(21);
    const hundreds = agents(300);
    expect(benchAgents(hundreds, hundreds.slice(0, 9))).toHaveLength(BENCH_LIMIT);
  });

  it('has one figure per agent, on one to four tables, at the full pitch up to 64 and smaller after', () => {
    expect(benchLayout(0)).toMatchObject({ tables: [], seats: [] });
    const cases: [number, number][] = [[1, 1], [10, 1], [16, 1], [17, 2], [64, 4], [65, 4], [91, 4], [96, 4], [400, 4]];
    for (const [count, tables] of cases) {
      const layout = benchLayout(count);
      expect(layout.seats, `${count}`).toHaveLength(Math.min(count, BENCH_LIMIT));
      expect(layout.tables, `${count}`).toHaveLength(tables);
    }
    expect(benchLayout(64).scale).toBeCloseTo(benchLayout(1).scale);
    expect(benchLayout(96).scale).toBeLessThan(benchLayout(64).scale);
    expect(benchLayout(96).scale).toBeGreaterThan(0.25);
  });

  it('keeps every figure and table inside the bench box, clear of each other and of its table', () => {
    for (const count of [1, 5, 16, 17, 40, 64, 65, 91, 96]) {
      const { tables, seats, scale } = benchLayout(count);
      const half = { w: DOT_PARTS[0].size[0] * scale / 2, d: DOT_PARTS[0].size[2] * scale / 2 };
      for (const table of tables) {
        expect(Math.abs(table.x - benchArea.x) + table.width / 2).toBeLessThanOrEqual(benchArea.width / 2);
        expect(Math.abs(table.z - benchArea.z) + table.depth / 2).toBeLessThanOrEqual(benchArea.depth / 2);
      }
      for (const [i, seat] of seats.entries()) {
        expect(Math.abs(seat.x - benchArea.x) + half.w, `${count}/${i}`).toBeLessThanOrEqual(benchArea.width / 2);
        expect(Math.abs(seat.z - benchArea.z) + half.d, `${count}/${i}`).toBeLessThanOrEqual(benchArea.depth / 2);
        // Beside a table, never in it.
        for (const table of tables) {
          const inside = Math.abs(seat.x - table.x) < table.width / 2 && Math.abs(seat.z - table.z) < table.depth / 2 + half.d;
          expect(inside, `${count}/${i}`).toBe(false);
        }
        for (const other of seats.slice(i + 1)) {
          const apart = Math.abs(seat.x - other.x) >= 2 * half.w || Math.abs(seat.z - other.z) >= 2 * half.d;
          expect(apart, `${count}/${i}`).toBe(true);
        }
      }
      // Each figure faces its table.
      for (const seat of seats) {
        const table = tables.reduce((near, t) => Math.abs(t.z - seat.z) < Math.abs(near.z - seat.z) ? t : near);
        expect(seat.heading).toBe(seat.z < table.z ? 0 : Math.PI);
        expect(Math.abs(seat.z - table.z)).toBeGreaterThan(BENCH_TABLE_DEPTH / 2);
      }
    }
  });

  it('stands in place of the meeting corner, one box to walk around, clear of the lounge', () => {
    const plain = floorObstacles(9);
    const benched = floorObstacles(9, true);
    expect(plain).toContain(meetingTable);
    expect(benched).not.toContain(meetingTable);
    expect(benched).toContain(benchArea);
    expect(benched).toHaveLength(plain.length - 4);
    expect(benchArea.z + benchArea.depth / 2).toBeLessThan(sofa.z - sofa.depth / 2);
  });
});
