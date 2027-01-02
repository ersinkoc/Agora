import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BACKGROUND_MS, heardBackground, nextBackground, restedBackground, settledBackground, UNHEARD_MS, type BackgroundV } from './agentLife';
import { idleStep, IDLE_WAIT_MS, NO_RESTS, UNREAD_WAIT_MS } from './idleTold';
import { stalled } from '../office/model';
import { backgroundCount, fleetParts } from './fleet';
import { applyEvent, emptyView, settleBackground, tiles, type View } from './view';
import type { AgentTileModel } from '../model';
import { shownState } from '../components/StateBadge';
import { fleetWords } from '../shell/FleetRing';

const T = 1_800_000_000_000, S = 1000;

/** Figures of one agent in turn: [seconds after its turn ended, permille]. The word at the end, `at` seconds after the turn's end. */
function word(cpus: number, before: number | undefined, said: [number, number][], at: number): boolean {
  let b: BackgroundV | undefined = before === undefined ? undefined : heardBackground(undefined, T - 5 * S, before, cpus);
  b = restedBackground(b, T);
  for (const [s, p] of said) b = heardBackground(b && settledBackground(b, T + s * S), T + s * S, p, cpus);
  return !!b && settledBackground(b, T + at * S).on;
}

describe('t-19505: busy in the background', () => {
  it('a build that goes on past the turn is said once by its machine: the word comes when that figure has stood two readings', () => {
    expect(word(12, 400, [], 24)).toBe(false);
    expect(word(12, 400, [], 25)).toBe(true);
  });
  it('one core kept busy reads the same on few processors and on many', () => {
    for (const [cpus, p] of [[16, 62], [32, 31], [128, 7]] as const) {
      expect(word(cpus, p, [], 24)).toBe(false);
      expect(word(cpus, p, [], 25)).toBe(true);
      expect(word(cpus, 0, [[12, p], [22, p]], 22)).toBe(true);
    }
  });
  it('work that ended with the turn is never said: the next reading falls within 20 s', () => {
    expect(word(12, 400, [[8, 210], [18, 2]], 60)).toBe(false);
  });
  it('the turn\'s own tail in the first figure does not count', () => {
    expect(word(12, 1, [[4, 400], [12, 400]], 12)).toBe(false);
    expect(word(12, 1, [[4, 400], [14, 2]], 60)).toBe(false);
    expect(word(12, 1, [[4, 400], [12, 400], [22, 400]], 22)).toBe(true);
  });
  it('rest is never said: what resting agents use (1 to 4 of 1000 on twelve), and a small figure that stands', () => {
    for (const p of [0, 1, 4, 12]) expect(word(12, p, [[60, p], [120, p]], 125)).toBe(false);
  });
  it('does not flicker: figures over and under in turn leave the word as it is', () => {
    const swing: [number, number][] = Array.from({ length: 12 }, (_, i) => [30 + i * 10, i % 2 ? 400 : 1]);
    for (let n = 1; n <= swing.length; n++) {
      expect(word(12, 400, swing.slice(0, n), 30 + n * 10 - 1)).toBe(true);
      expect(word(12, 1, swing.slice(0, n), 30 + n * 10 - 1)).toBe(false);
    }
  });
  it('goes 25 s after the work fell, or with two figures in turn', () => {
    expect(word(12, 400, [[40, 2]], 64)).toBe(true);
    expect(word(12, 400, [[40, 2]], 65)).toBe(false);
    expect(word(12, 400, [[40, 2], [50, 1]], 50)).toBe(false);
  });
  it('goes when the machine says nothing any more, and a figure after such a silence is a first one', () => {
    expect(word(12, 400, [[60, 400]], 60 + UNHEARD_MS / S)).toBe(true);
    expect(word(12, 400, [[60, 400]], 61 + UNHEARD_MS / S)).toBe(false);
    expect(word(12, 400, [[60, 400], [300, 400]], 301)).toBe(false);
  });
  it('figures that arrive all at once are one reading', () => {
    expect(word(32, 0, [[120, 31], [120, 31], [120, 31]], 121)).toBe(false);
  });
  it('knows nothing without the machine\'s processor count', () => expect(heardBackground(undefined, T, 900, 0)).toBeUndefined());
  it('says when time alone changes it, and nothing for an agent at rest', () => {
    const b = restedBackground(heardBackground(undefined, T - S, 400, 12), T)!;
    expect(nextBackground(b)).toBe(T + BACKGROUND_MS);
    const on = settledBackground(b, T + BACKGROUND_MS);
    expect(nextBackground(on)).toBe(T - S + UNHEARD_MS + 1);
    expect(nextBackground(heardBackground(on, T + 40 * S, 1, 12)!)).toBe(T + 40 * S + BACKGROUND_MS);
    expect(nextBackground(heardBackground(undefined, T, 2, 12)!)).toBeUndefined();
  });
});

describe('t-19505: in the window', () => {
  let v: View, seq = 0;
  const say = (body: string, e: object) => applyEvent(v, ++seq, { producerId: 'n', body, [body]: { agentId: 'agent-1', ...e } } as never);
  const use = (cpuPermille: number) => say('agentResources', { cpuPermille, memoryBytes: 9, processes: 2, atMs: Date.now() });
  const tile = () => tiles(v)[0]!;
  const after = (s: number) => { vi.setSystemTime(Date.now() + s * S); return settleBackground(v, Date.now()); };
  beforeEach(() => {
    vi.useFakeTimers(); vi.setSystemTime(T); v = emptyView(); seq = 0;
    v.nodes.set('n', { id: 'n', name: 'n', online: true, machine: { cpuCount: 12 } } as never);
    say('agentStarted', { kind: 'claude-code', nodeId: 'n' });
  });
  afterEach(() => vi.useRealTimers());

  it('an idle agent gets it, keeps its state and its count, and the next turn takes it away', () => {
    say('agentStateChanged', { state: 1 }); use(400);
    expect(tile()).toMatchObject({ state: 'working' });
    say('agentStateChanged', { state: 3 });
    expect(after(1)).toEqual({ changed: false, nextAt: T + BACKGROUND_MS });
    expect(tile().background).toBeUndefined();
    expect(after(24).changed).toBe(true);
    expect(tile()).toMatchObject({ state: 'idle', background: true });
    expect(fleetParts(tiles(v)).idle).toBe(1);
    expect(backgroundCount(tiles(v))).toBe(1);
    say('agentStateChanged', { state: 1 });
    expect(tile().background).toBeUndefined();
    say('agentStateChanged', { state: 3 });
    expect(tile().background).toBeUndefined();
  });
  it('a machine that is away, and a plain shell, never have it', () => {
    say('agentStateChanged', { state: 3 }); use(400); after(26);
    expect(tile().background).toBe(true);
    v.nodes.get('n')!.online = false;
    expect(tile().background).toBeUndefined();
    v.nodes.get('n')!.online = true; v.agents.values().next().value!.kind = 'shell';
    expect(tile().background).toBeUndefined();
  });
  it('asks for no look while nobody computes', () => {
    say('agentStateChanged', { state: 3 }); use(2);
    expect(after(5)).toEqual({ changed: false, nextAt: undefined });
  });
});

it('t-19505: it is not told of as finished and idle while it computes; the two minutes start when that ends', () => {
  const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'a', accent: '', machine: 'm', workspace: '', state: 'idle', preview: '', ...over });
  const step = (book: typeof NO_RESTS, a: AgentTileModel, now: number, came: string[] = []) => idleStep(book, [a], came, now, () => false);
  let r = step(NO_RESTS, agent(), 0, ['n/a']);
  r = step(r.book, agent({ background: true }), 25 * S);
  r = step(r.book, agent({ background: true }), IDLE_WAIT_MS * 3);
  expect(r.tell).toEqual([]);
  r = step(r.book, agent(), IDLE_WAIT_MS * 4);
  expect(r).toMatchObject({ tell: [], nextAt: IDLE_WAIT_MS * 5 });
  expect(step(r.book, agent(), IDLE_WAIT_MS * 5).tell).toEqual(['n/a']);
});
it('t-19505: programs that never end hold the line back ten minutes at most, a job as long as it runs', () => {
  const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: 'n/a', name: 'a', accent: '', machine: 'm', workspace: '', state: 'idle', preview: '', ...over });
  const start = idleStep(NO_RESTS, [agent()], ['n/a'], 0, () => false).book;
  const run = (over: Partial<AgentTileModel>) => {
    let book = start; const told: number[] = [];
    for (let s = 30; s <= 660; s += 30) { const r = idleStep(book, [agent(over)], [], s * S, () => false); book = r.book; if (r.tell.length) told.push(s); }
    return told;
  };
  expect(run({ background: true })).toEqual([UNREAD_WAIT_MS / S]);
  expect(idleStep(start, [agent({ background: true })], [], 30 * S, () => false).nextAt).toBe(UNREAD_WAIT_MS);
  expect(run({ background: true, jobs: { running: 1, waiting: 0 } as never })).toEqual([]);
});
it('t-19505: in the Office an idle agent with a task in hand is not stalled while its programs work', () => {
  const a = { id: 'a', name: 'a', state: 'idle' as const, assigned: true };
  expect(stalled(a, true)).toBe(true);
  expect(stalled({ ...a, background: true }, true)).toBe(false);
});

describe('t-19505: the words', () => {
  it('stand with an idle agent only; what is stronger wins', () => {
    expect(shownState({ state: 'idle', background: true })).toMatchObject({ state: 'idle', word: 'Idle · busy in the background', short: 'Idle · background' });
    expect(shownState({ state: 'working', background: true })).toEqual({ state: 'working' });
    expect(shownState({ state: 'idle', background: true, away: true }).state).toBe('unknown');
    expect(shownState({ state: 'idle' })).toEqual({ state: 'idle' });
  });
  it('the count of idle agents stays and says how many of them', () => {
    const c = { working: 2, idle: 4, waiting: 0, away: 1 };
    expect(fleetWords(c).replace(/[\u2068\u2069]/g, '')).toBe('2 working, 4 idle, 1 away');
    expect(fleetWords(c, 1).replace(/[\u2068\u2069]/g, '')).toBe('2 working, 4 idle, 1 of them busy in the background, 1 away');
  });
});
