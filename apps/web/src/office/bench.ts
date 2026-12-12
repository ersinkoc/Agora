import { benchArea } from './floorPlan';

/** t-6313 step 9 (O5): a hot-desk bench seats at most this many agents; the floor's "+N" counts the rest. */
export const BENCH_LIMIT = 96;
const TABLE_LENGTH = 2.5;
export const BENCH_TABLE_DEPTH = 0.26;
const FULL_PITCH = 0.3;
const FULL_SCALE = 0.45;
const SEATS_PER_TABLE = 16;
const MAX_TABLES = 4;
/** A crowd figure's depth at scale 1 (crowdDots.ts DOT_PARTS), to stand it clear of the table's edge. */
const FIGURE_DEPTH = 0.36;

/** The agents of a floor that get no desk, in the floor's order, at most BENCH_LIMIT: the bench's figures. */
export function benchAgents<T extends { id: string }>(agents: readonly T[], desks: readonly T[]): T[] {
  if (agents.length <= desks.length) return [];
  const atDesks = new Set(desks.map((agent) => agent.id));
  return agents.filter((agent) => !atDesks.has(agent.id)).slice(0, BENCH_LIMIT);
}

export interface BenchTable { x: number; z: number; width: number; depth: number }
export interface BenchSeat { x: number; z: number; heading: number }
/** `scale`: of every seat's crowd figure (crowdDots.ts), which shrinks with the pitch. */
export interface BenchLayout { tables: BenchTable[]; seats: BenchSeat[]; scale: number }

/**
 * The bench for `count` agents without a desk, in the floor's frame, inside `benchArea`: one to four long tables along x, a row of
 * standing figures on each side. Up to 64 agents stand 0.3 apart; past that the four tables take up to twelve a side, the pitch and
 * the figures shrinking with it, so a crowded floor looks crowded. At most BENCH_LIMIT.
 */
export function benchLayout(count: number): BenchLayout {
  const n = Math.min(Math.max(0, Math.floor(count)), BENCH_LIMIT);
  if (!n) return { tables: [], seats: [], scale: FULL_SCALE };
  const tableCount = Math.min(MAX_TABLES, Math.ceil(n / SEATS_PER_TABLE));
  const perSide = Math.ceil(n / (2 * tableCount));
  const pitch = Math.min(FULL_PITCH, TABLE_LENGTH / perSide);
  const scale = FULL_SCALE * pitch / FULL_PITCH;
  const row = benchArea.depth / tableCount;
  const top = benchArea.z - benchArea.depth / 2;
  const tables = Array.from({ length: tableCount }, (_, t) =>
    ({ x: benchArea.x, z: top + row * (t + 0.5), width: TABLE_LENGTH + 0.1, depth: BENCH_TABLE_DEPTH }));
  const reach = BENCH_TABLE_DEPTH / 2 + 0.04 + FIGURE_DEPTH * scale / 2;
  const seats: BenchSeat[] = [];
  for (let i = 0; i < n; i++) {
    // Seats fill one side of a table, then its other side, then the next table; each side's row is centred on its table.
    const group = Math.floor(i / perSide);
    const table = tables[Math.floor(group / 2)]!;
    const side = group % 2 ? 1 : -1;
    const inGroup = Math.min(perSide, n - group * perSide);
    const k = i - group * perSide;
    seats.push({ x: table.x + (k - (inGroup - 1) / 2) * pitch, z: table.z + side * reach, heading: side < 0 ? 0 : Math.PI });
  }
  return { tables, seats, scale };
}
