// @vitest-environment jsdom
// t-18336: what Needs you says of a flow's waits and pauses: when a wait began, how long Later holds, and which board a notice is about.
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { flowKey, type FlowSource, type ProjectFlow } from '../flows/flowSource';
import { flowEndPlace, flowEnds, flowEndsLater, flowSince } from './flowEnds';
import { flowRows } from './notices';
import { applyEvent, boards, emptyView, fromSnapshot, type BoardModel } from './view';

const T0 = 1_000_000_000_000, MIN = 60_000, HOUR = 60 * MIN;
const states = agora.v1.TaskFlowRunState;
const writable = agora.v1.LocalTaskBoardState.LOCAL_TASK_BOARD_STATE_WRITABLE;
const p = 'github.com/owner/repo#root';

describe('the time a card began to wait', () => {
  const run = (state = states.TASK_FLOW_RUN_STATE_WAITING, loopCount = 0) => ({ name: 'bugs', flowSha256: new Uint8Array(32).fill(1), stepId: 'c', loopCount, state });
  const writers = {
    'a machine’s own board': (v: ReturnType<typeof emptyView>, pos: number, atMs: number, title: string, flowRun: object) => applyEvent(v, pos, { producerId: 'alpha', atMs,
      body: 'localTaskBoardChanged', localTaskBoardChanged: { projectId: p, revision: pos, state: writable, upsert: { taskId: 't-1', title, flowRun } } } as never),
    'the shared board': (v: ReturnType<typeof emptyView>, pos: number, atMs: number, title: string, flowRun: object) => applyEvent(v, pos, { producerId: 'hub', atMs,
      body: 'taskChanged', taskChanged: { projectId: p, taskId: 't-1', title, flowRun } } as never),
  };
  const since = (v: ReturnType<typeof emptyView>) => boards(v).flatMap((b) => b.tasks)[0]!.flowAtMs;
  it.each(Object.entries(writers))('%s: an edit leaves it, a move of the run sets it', (_, say) => {
    const v = emptyView();
    say(v, 1, T0, 'Fix', run());
    expect(since(v)).toBe(T0);
    say(v, 2, T0 + 8 * MIN, 'Fix it', run());
    expect(since(v)).toBe(T0);
    say(v, 3, T0 + 9 * MIN, 'Fix it', run(states.TASK_FLOW_RUN_STATE_RUNNING));
    expect(since(v)).toBe(T0 + 9 * MIN);
    say(v, 4, T0 + HOUR, 'Fix it', run(states.TASK_FLOW_RUN_STATE_WAITING, 1));
    expect(since(v)).toBe(T0 + HOUR);
  });
  it('an edit of a card this window found waiting leaves its time unknown, for the history to say', () => {
    const v = fromSnapshot({ nodes: [{ nodeId: 'alpha', online: true }], localReviewBoards: [{ nodeId: 'alpha', projectId: p, revision: 1, state: writable }],
      tasks: [{ projectId: p, taskId: 't-1', title: 'Fix', localBoardNodeId: 'alpha', flowRun: run() }] } as never);
    writers['a machine’s own board'](v, 2, T0 + 8 * MIN, 'Fix it', run());
    expect(since(v)).toBeUndefined();
  });
  it('a window opened later reads the flow’s own last step, not a later edit', () => {
    const K = agora.v1.TaskHistoryKind;
    const step = { kind: K.TASK_HISTORY_KIND_FLOW_STEP, atMs: T0, text: 'c · taken · went back 0', actorAgentId: 'flow:bugs' };
    expect(flowSince([step, { kind: K.TASK_HISTORY_KIND_EDITED, atMs: T0 + 8 * MIN }] as never)).toBe(T0);
    expect(flowSince([{ kind: K.TASK_HISTORY_KIND_EDITED, atMs: T0 + 8 * MIN }] as never)).toBe(T0 + 8 * MIN);
    expect(flowSince([])).toBe(0);
  });
});

describe('Later holds for one wait or pause', () => {
  const flow = (atOnce: number) => ({ key: p, projectId: p, name: 'bugs', sha: 'aa', state: 'enabled', bindings: [], limits: { tasks: 1, stepsPerTask: 50, checksPerHour: 20 },
    issuedAtMs: T0, expiresAtMs: T0 + 24 * HOUR, changedAtMs: T0, includeSkipPermissions: false,
    flow: { name: 'bugs', steps: [{ id: 'c', kind: 'give', slot: 'dev', next: { to: 0 } }], slots: ['dev'], atOnce } }) as unknown as ProjectFlow;
  const board = (over: object | undefined, id = 't-1') => ({ projectId: p, project: 'p', leases: [], tasks: [{ id: `p/${id}`, taskId: id, title: 'Fix', status: 'open', owner: '',
    flowAtMs: T0, ...(over ? { flowRun: { sha: 'aa', stepId: 'c', name: 'bugs', loopCount: 0, ...over } } : {}) }] }) as unknown as BoardModel;
  const told = (atOnce: number, b: BoardModel) => {
    const f = flow(atOnce);
    const source = { offered: () => true, owner: () => true, flow: () => f, flows: () => [f], machines: () => [], version: 1 } as unknown as FlowSource;
    return flowEnds(source, [b], T0 + 11 * MIN, flowEndsLater.get()).ends;
  };
  const cases = [
    ['a wait at a give', 5, { state: 'waiting' }],
    ['a pause, one task at a time', 1, { state: 'paused', pausedWhy: 'refused' }],
    ['a pause of the only task a flow of several may still take', 5, { state: 'paused', pausedWhy: 'lost' }],
  ] as const;
  it.each(cases)('%s: put off, seen to end, told again', (_, atOnce, over) => {
    localStorage.clear(); window.dispatchEvent(new StorageEvent('storage', { key: null }));
    const [first] = told(atOnce, board(over));
    flowEndsLater.add(first!.key);
    // The same wait stays put off: over an edit, over a reload, and while this window does not hold its board or its card.
    flowEndsLater.settle([board(over)]); flowEndsLater.settle([]); flowEndsLater.settle([board(over, 't-9')]);
    expect(told(atOnce, board(over))).toEqual([]);
    window.dispatchEvent(new StorageEvent('storage', { key: null }));
    expect(told(atOnce, board(over))).toEqual([]);
    // Seen to end: the run went on, or was stopped for this task.
    flowEndsLater.settle([board(undefined)]);
    expect(told(atOnce, board(over))).toHaveLength(1);
    expect(localStorage.getItem('agora.flowEndsLater')).toBe('[]');
  });
  it.each(cases)('%s: one that came back after another turn is told, though this window was closed meanwhile', (_, atOnce, over) => {
    localStorage.clear(); window.dispatchEvent(new StorageEvent('storage', { key: null }));
    flowEndsLater.add(told(atOnce, board(over))[0]!.key);
    expect(told(atOnce, board({ ...over, loopCount: 1 }))).toHaveLength(1);
  });
  it('the end of a flow stays put off, and so does what this version cannot read', () => {
    flowEndsLater.add('flow-end:p:aa:1:soon'); flowEndsLater.add('flow-paused:p:aa:1:p/t-1:c:0');
    flowEndsLater.settle([board(undefined)]);
    expect([...flowEndsLater.get()]).toEqual(expect.arrayContaining(['flow-end:p:aa:1:soon', 'flow-paused:p:aa:1:p/t-1:c:0']));
  });
});

describe('two boards of one project', () => {
  const list = () => boards(fromSnapshot({ nodes: [{ nodeId: 'alpha', online: true, hostname: 'alpha' }],
    localReviewBoards: [{ nodeId: 'alpha', projectId: p, revision: 1, state: writable }],
    tasks: [{ projectId: p, taskId: 't-1', title: 'Shared one', fields: {} }, { projectId: p, taskId: 't-1', title: 'Own one', localBoardNodeId: 'alpha' },
      { projectId: p, taskId: 't-2', title: 'Only here', fields: {} }] } as never));
  it('a flow’s message names a card only when one board has that number', () => {
    const title = (taskId: string) => flowRows([{ id: 'f', projectId: p, taskId, flowName: 'x', text: 'ok', createdMs: 1 }], list())[0]!.title;
    expect(title('t-1')).toBeUndefined();
    expect(title('t-2')).toBe('Only here');
  });
  it('Open flow leads to the board whose flow it is', () => {
    const all = list(), own = all.find((b) => b.writer)!, shared = all.find((b) => !b.writer)!;
    const place = (b: BoardModel, among = all) => flowEndPlace(among, { at: flowKey(b)!, projectId: b.projectId });
    expect(place(own)).toEqual({ board: own, own: true });
    const alone = [{ ...shared, teamWriter: undefined }];
    expect(place(alone[0]!, alone)).toEqual({ board: alone[0], own: false });
    expect(flowEndPlace([shared], { at: flowKey(own)!, projectId: p })).toBeUndefined();
  });
});
