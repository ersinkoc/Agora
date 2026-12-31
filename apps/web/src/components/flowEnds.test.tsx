// @vitest-environment jsdom
// t-15686: a flow's end is told to its owner two hours before it (half its time for a short one) and when it has come: when, to whom, how
// often, and what the card does.
import { readFileSync } from 'node:fs';
import { act, useContext } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { FlowSource, ProjectFlow } from '../flows/flowSource';
import { DEFAULT_LIMITS } from '../flows/flowSource';
import { setLanguage } from '../i18n';
import { notifyText } from '../net/attention';
import type { NoticeItem } from '../net/fleet';
import { changes } from '../net/finished';
import { flowEnds, flowEndsLater, type FlowEnd } from '../net/flowEnds';
import { needsCount } from '../net/homeQueue';
import type { BoardModel } from '../net/view';
import { ASKED_MS, FlowEndCards, FlowEnds, useAskedFlow, useFlowEnds } from './FlowEndCard';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const MIN = 60_000, HOUR = 60 * MIN, T0 = Date.UTC(2027, 0, 5, 9);
const flow = (hours: number, over: Partial<ProjectFlow> = {}): ProjectFlow => ({ key: 'p', projectId: 'p', name: 'bugs', sha: 'aa', state: 'enabled', bindings: [], limits: DEFAULT_LIMITS,
  issuedAtMs: T0, expiresAtMs: T0 + hours * HOUR, changedAtMs: T0, includeSkipPermissions: false, ...over });
const run = (sha: string, state: string) => ({ flowRun: { sha, state, stepId: 's', name: 'bugs' } });
const board = { projectId: 'p', project: 'login-fix', tasks: [run('aa', 'running'), run('aa', 'paused'), run('aa', 'ended'), run('bb', 'running')] } as unknown as BoardModel;
const source = (flows: ProjectFlow[], over: Partial<FlowSource> = {}): FlowSource => ({ version: 1, offered: () => true, owner: () => true, machines: () => [],
  flow: () => flows.at(-1), flows: () => flows, ...over });
const at = (s: FlowSource, now: number, later?: ReadonlySet<string>) => flowEnds(s, [board], now, later);
const stages = (s: FlowSource, now: number) => at(s, now).ends.map((e) => (e.over ? 'over' : 'soon'));

describe('when a flow is told about', () => {
  it.each([[24, 22 * HOUR], [4, 2 * HOUR], [3, 90 * MIN], [1, 30 * MIN]])('a flow of %d hours', (hours, due) => {
    const s = source([flow(hours)]);
    expect(at(s, T0 + due - MIN)).toEqual({ ends: [], nextAt: T0 + due });
    expect(stages(s, T0 + due + MIN)).toEqual(['soon']);
    expect(at(s, T0 + due + MIN).nextAt).toBe(T0 + hours * HOUR);
    expect(stages(s, T0 + hours * HOUR - MIN)).toEqual(['soon']);
    // Its machine may be away and not have said the end yet: the signed time holds.
    expect(stages(s, T0 + hours * HOUR + MIN)).toEqual(['over']);
  });
  it('the machine saying the end is the same stage as the clock reaching it', () => {
    const byClock = at(source([flow(4)]), T0 + 4 * HOUR + 1).ends, said = at(source([flow(4, { state: 'expired' })]), T0 + 4 * HOUR + 5).ends;
    expect(said).toEqual(byClock);
    expect(said[0]).toMatchObject({ name: 'bugs', projectId: 'p', tasks: 2, over: true });
  });
  it('starting again, stopping or replacing takes it away, and the new signature is told again', () => {
    const late = T0 + 3 * HOUR;
    expect(stages(source([flow(4, { state: 'stopped' })]), late)).toEqual([]);
    expect(stages(source([flow(4, { state: 'replaced' })]), late)).toEqual([]);
    const again = flow(28, { issuedAtMs: late });
    expect(stages(source([again]), late + MIN)).toEqual([]);
    const first = at(source([flow(4)]), late).ends[0]!.key, second = at(source([again]), T0 + 27 * HOUR).ends[0]!.key;
    expect(second).not.toBe(first);
  });
  it('several flows: the soonest first, each once', () => {
    const s = source([flow(24, { sha: 'bb', name: 'docs' }), flow(23)]);
    expect(at(s, T0 + 22.5 * HOUR).ends.map((e) => [e.name, e.tasks])).toEqual([['bugs', 2], ['docs', 1]]);
  });
  it('not to another person, not where flows are not offered, not without the times', () => {
    const late = T0 + 3 * HOUR;
    expect(stages(source([flow(4)], { owner: () => false }), late)).toEqual([]);
    expect(stages(source([flow(4)], { offered: () => false }), late)).toEqual([]);
    expect(stages(source([flow(4, { known: 'runs' })]), late)).toEqual([]);
    expect(stages(source([flow(4, { state: 'expired', known: 'state', issuedAtMs: 0, expiresAtMs: 0 })]), late)).toEqual([]);
    expect(flowEnds(undefined, [board], late)).toEqual({ ends: [] });
  });
  it('Later holds for its stage only', () => {
    const s = source([flow(4)]), soon = at(s, T0 + 3 * HOUR).ends[0]!.key;
    expect(at(s, T0 + 3 * HOUR, new Set([soon])).ends).toEqual([]);
    expect(at(s, T0 + 5 * HOUR, new Set([soon])).ends).toHaveLength(1);
  });
});

describe('a flow that stands still at a paused task (t-17060)', () => {
  const paused = (over: object = {}) => ({ id: 'p/t-1', title: 'Fix the bill', flowRun: { sha: 'aa', state: 'paused', stepId: 'c', name: 'bugs', loopCount: 0, pausedWhy: 'refused', ...over } });
  const on = (tasks: object[], now = T0 + MIN, later?: ReadonlySet<string>, f = flow(24)) => flowEnds(source([f]), [{ ...board, tasks } as unknown as BoardModel], now, later);
  it('counts work once and only tells a full pause, regardless of board order', () => {
    const f = flow(24, { flow: { name: 'bugs', steps: [], slots: [], atOnce: 5 } });
    const cards = Array.from({ length: 5 }, (_, i) => ({ ...paused(), id: 'p/' + i }));
    const first = cards.slice(0, 1);
    expect(on(first, undefined, undefined, f).ends).toEqual([]);
    expect(on([...cards.slice(0, 4), { ...paused(), flowReview: true }, { ...paused(), fields: { archived: true } }], undefined, undefined, f).ends).toEqual([]);
    expect(on([...cards.slice(0, 4), paused({ state: 'running' })], undefined, undefined, f).ends).toEqual([]);
    expect(on(first, undefined, undefined, { ...f, used: { tasks: f.limits.tasks } }).ends).toHaveLength(1);
    const all = on(cards, undefined, undefined, f).ends;
    expect(all).toMatchObject([{ tasks: 5 }]);
    const later = new Set([all[0]!.key]);
    expect(on([...cards].reverse(), undefined, later, f).ends).toEqual([]);
    expect(on([...cards.slice(0, 4), { ...paused({ pausedWhy: 'lost' }), id: 'p/4' }], undefined, later, f).ends).toHaveLength(1);
  });
  it('waits ten minutes at a give, from the change or the latest known history, never at an ask', () => {
    const f = flow(24, { flow: { name: 'bugs', steps: [{ id: 'c', kind: 'give', slot: 'dev', next: { to: 0 } }], slots: ['dev'], atOnce: 5 } });
    const waiting = { ...paused({ state: 'waiting' }), taskId: 't-1' };
    const live = [{ ...waiting, flowAtMs: T0 }];
    expect(on(live, T0 + 10 * MIN - 1, undefined, f)).toEqual({ ends: [], nextAt: T0 + 10 * MIN });
    const due = on(live, T0 + 10 * MIN, undefined, f).ends;
    expect(due).toMatchObject([{ unassigned: waiting.title }]);
    expect(on(live, T0 + 11 * MIN, new Set([due[0]!.key]), f).ends).toEqual([]);
    const reload = on([waiting], T0 + 11 * MIN, undefined, f);
    expect(reload.ends).toEqual([]);
    expect(reload.reads).toMatchObject([{ task: 't-1' }]);
    const snapshot = { ...board, tasks: [waiting] } as unknown as BoardModel;
    expect(flowEnds(source([f]), [snapshot], T0 + 11 * MIN, undefined, new Map([[reload.reads![0]!.key, T0]])).ends).toEqual(due);
    expect(on(live, T0 + 11 * MIN, undefined, { ...f, flow: { ...f.flow!, steps: [{ id: 'c', kind: 'ask', on: 'review', next: { to: 0 } }] } }).ends).toEqual([]);
    expect(on(live, T0 + 11 * MIN, undefined, { ...f, state: 'stopped' }).ends).toEqual([]);
  });
  it('keeps owner stops silent and reports the mixed refusal once even after a reorder', () => {
    const f = flow(24, { flow: { name: 'bugs', steps: [], slots: [], atOnce: 2 } });
    const first = paused({ pausedWhy: 'stopped' });
    const other = { ...first, id: 'p/t-2' };
    expect(on([first, other], undefined, undefined, f).ends).toEqual([]);
    const mix = [first, { ...other, flowRun: paused().flowRun }];
    const alerts = on(mix, undefined, undefined, f).ends;
    expect(alerts).toMatchObject([{ tasks: 2, pausedTasks: [{ id: 'p/t-1' }, { id: 'p/t-2' }] }]);
    expect(on(mix.reverse(), undefined, new Set([alerts[0]!.key]), f).ends).toEqual([]);
  });
  it('uses the same default as agora_core::flow_run::Budget::resolve for zero tasks', () => {
    const engine = readFileSync('../../crates/agora-core/src/flow_run.rs', 'utf8');
    const tasks = Number(/pub const DEFAULT_TASKS: u32 = (\d+);/.exec(engine)?.[1]);
    expect(tasks).toBe(DEFAULT_LIMITS.tasks);
    const f = flow(24, { flow: { name: 'bugs', steps: [], slots: [], atOnce: 5 }, limits: { ...DEFAULT_LIMITS, tasks: 0 } });
    expect(on([paused()], undefined, undefined, { ...f, used: { tasks: tasks - 1 } }).ends).toEqual([]);
    expect(on([paused()], undefined, undefined, { ...f, used: { tasks } }).ends).toHaveLength(1);
  });
  it('is told once, with its task and why, and without a sound', () => {
    const [e] = on([paused()]).ends;
    expect(e).toMatchObject({ over: false, sinceMs: 0, paused: { task: 'Fix the bill', why: 'refused' } });
    expect(on([paused()], T0 + MIN, new Set([e!.key])).ends).toEqual([]);
    // Set up again and paused again is a new word.
    expect(on([paused()], T0 + MIN, new Set([e!.key]), flow(24, { issuedAtMs: T0 + 1 })).ends).toHaveLength(1);
  });
  it('is not told while a run of the same version goes on, of another version, or when the time is over', () => {
    expect(on([paused(), paused({ state: 'waiting' })]).ends).toEqual([]);
    expect(on([paused({ sha: 'cc' })]).ends).toEqual([]);
    expect(on([paused({ state: 'ended' })]).ends).toEqual([]);
    expect(on([paused()], T0 + 25 * HOUR).ends).toMatchObject([{ over: true }]);
    expect(on([paused()], T0 + 25 * HOUR).ends[0]?.paused).toBeUndefined();
  });
});

describe('how it is told', () => {
  const end = (over: boolean, sinceMs = T0): FlowEnd => ({ key: `k${over}`, at: 'p', sha: 'aa', projectId: 'p', name: 'bugs', over, endsAtMs: T0, sinceMs, tasks: 0 });
  const item = (e: FlowEnd): NoticeItem => ({ kind: 'flow', key: e.key, end: e });
  it('sounds once, when the stage comes, and not in a window opened later', () => {
    const before = changes(undefined, [], [], T0).next;
    const came = changes(before, [], [item(end(false))], T0 + 1000);
    expect(came.events).toEqual([{ kind: 'needs-you', agent: 'kfalse' }]);
    expect(changes(came.next, [], [item(end(false))], T0 + HOUR).events).toEqual([]);
    expect(changes(before, [], [item(end(false))], T0 + HOUR).events).toEqual([]);
  });
  it('a notification never calls it an agent, nor names it', () => {
    expect(notifyText([item(end(false))], 'named').body.id).toBe('notify-body-flow-soon');
    expect(notifyText([item(end(true))], 'named').body.id).toBe('notify-body-flow-over');
    expect(notifyText([item(end(true)), item(end(false))], 'generic').body).toEqual({ id: 'attention-banner', params: { count: 2 } });
  });
  it('Home counts it', () => { expect(needsCount({ approvals: [], fleet: [], flowEnds: 1 })).toBe(1); });
});

describe('the card', () => {
  let host: HTMLElement, root: Root;
  beforeEach(() => { setLanguage('en'); localStorage.clear(); window.dispatchEvent(new StorageEvent('storage', { key: null })); vi.useFakeTimers({ now: T0 }); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
  afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });
  const lists: (readonly FlowEnd[])[] = [];
  const open = vi.fn();
  function Page({ s, boards }: { s: FlowSource; boards: BoardModel[] }) {
    const ends = useFlowEnds(s, boards);
    lists.push(ends);
    return <FlowEnds.Provider value={{ ends, onOpen: open }}><FlowEndCards /><Count /></FlowEnds.Provider>;
  }
  const Count = () => <i>{useContext(FlowEnds).ends.length}</i>;
  const draw = (s: FlowSource, boards = [board]) => act(() => root.render(<Page s={s} boards={boards} />));
  const button = (word: string) => [...host.querySelectorAll('button')].find((b) => b.textContent === word)!;
  const pass = (ms: number) => act(() => { vi.advanceTimersByTime(ms); });

  it('comes by itself, opens the flow, goes with Later, and comes once more at the end', () => {
    draw(source([flow(4)]));
    pass(2 * HOUR - MIN);
    expect(host.querySelector('[data-flow-end]')).toBeNull();
    pass(2 * MIN);
    expect(host.querySelector('[data-flow-end="soon"]')!.textContent).toContain('It has 2 tasks in hand.');
    act(() => button('Open flow').click());
    expect(open).toHaveBeenCalledWith(expect.objectContaining({ projectId: 'p' }));
    act(() => button('Later').click());
    expect(host.querySelector('[data-flow-end]')).toBeNull();
    pass(2 * HOUR);
    expect(host.querySelector('[data-flow-end="over"]')!.textContent).toContain('2 tasks wait in it.');
  });
  it('a computer that slept over the moment tells it within a minute of waking', () => {
    draw(source([flow(24)]));
    vi.setSystemTime(T0 + 23 * HOUR);
    pass(MIN);
    expect(host.querySelector('[data-flow-end="soon"]')).not.toBeNull();
  });
  it('Later in another window of this browser holds here', () => {
    draw(source([flow(1)]));
    pass(31 * MIN);
    const { key } = lists.at(-1)![0]!;
    localStorage.setItem('agora.flowEndsLater', JSON.stringify([key]));
    act(() => { window.dispatchEvent(new StorageEvent('storage', { key: 'agora.flowEndsLater' })); });
    expect(host.querySelector('[data-flow-end]')).toBeNull();
    expect(flowEndsLater.get().has(key)).toBe(true);
  });
  it('keeps the same list while the boards change around it', () => {
    const s = source([flow(1)]);
    draw(s); pass(31 * MIN);
    const was = lists.at(-1);
    draw(s, [{ ...board }]);
    expect(lists.at(-1)).toBe(was);
  });
});

// t-18336
describe('a request to open a flow that finds no page', () => {
  it('is let go after a while, and not before', () => {
    vi.useFakeTimers();
    const host = document.createElement('div'), root = createRoot(host), letGo = vi.fn();
    const Ask = ({ asked }: { asked?: { at: string; sha: string } }) => { useAskedFlow(asked, letGo); return null; };
    try {
      act(() => root.render(<Ask asked={{ at: 'p', sha: 'aa' }} />));
      vi.advanceTimersByTime(ASKED_MS - 1);
      expect(letGo).not.toHaveBeenCalled();
      vi.advanceTimersByTime(1);
      expect(letGo).toHaveBeenCalledTimes(1);
      act(() => root.render(<Ask asked={{ at: 'p', sha: 'bb' }} />));
      act(() => root.render(<Ask />));
      vi.advanceTimersByTime(ASKED_MS);
      expect(letGo).toHaveBeenCalledTimes(1);
    } finally { act(() => root.unmount()); vi.useRealTimers(); }
  });
});

describe('a window whose link is down', () => {
  it('keeps what was put off, though its old boards show another step', () => {
    const key = JSON.stringify(['flow-give', 'p', 'aa', 1, [['p/t-1', 'c', 0]]]);
    const boards = [{ projectId: 'p', project: 'p', leases: [], folders: [], tasks: [{ id: 'p/t-1', taskId: 't-1', title: 'Fix', status: 'open', owner: '' }] }] as unknown as BoardModel[];
    const source = { offered: () => false, owner: () => true, flow: () => undefined, flows: () => [], machines: () => [], version: 1 } as unknown as FlowSource;
    const root = createRoot(document.createElement('div'));
    const Window = ({ live }: { live: boolean }) => { useFlowEnds(source, boards, undefined, live); return null; };
    act(() => flowEndsLater.add(key));
    act(() => root.render(<Window live={false} />));
    expect(flowEndsLater.get().has(key)).toBe(true);
    act(() => root.render(<Window live />));
    expect(flowEndsLater.get().has(key)).toBe(false);
    act(() => root.unmount());
  });
});
