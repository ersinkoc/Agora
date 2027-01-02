import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import type { AgentTileModel } from '../model';
import { boards, fromSnapshot } from '../net/view';
import type { ApprovalModel, BoardModel, BoardTaskModel, MachineModel, MessageModel } from '../net/view';
import { agentDoing, onBreak, stateDoing, checkpointNote, floorChangedFiles, sharingWorkspace, buildingCounts, buildingProjects, floorRows, needsYouTarget, labelModeFrom, campusTagged, mapLabelModeFrom, officeLabels, projectChips, officeActivity, officePlan, stalled, stateCounts, type OfficeAgent, type OfficeBuilding, type OfficeFloor } from './model';
import { campusOverview } from './overview';
import { findPlaces, officePlaces } from './directory';

const machine = (id: string, name = id, online = true): MachineModel =>
  ({ id, name, online, os: 'linux', agentsRunning: 0, lastSeenMs: 1 });
const agent = (id: string, overrides: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name: id, machine: 'same-name', machineId: id.split('/')[0], workspace: 'folder', project: 'project', projectId: 'p',
    state: 'working', preview: '', accent: '', ...overrides });
const board = (tasks: BoardTaskModel[] = []): BoardModel =>
  ({ projectId: 'p', project: 'project', folders: [{ nodeId: 'c', machine: 'quiet', path: '/p' }], leases: [], tasks });
const message = (fromId: string, toId: string, overrides: Partial<MessageModel> = {}): MessageModel =>
  ({ from: fromId, to: toId, fromId, toId, atMs: 1, body: 'hello', crossMachine: false, ...overrides });

describe('Office projection', () => {
  it('gives each local machine its own board and leaves other floors on the shared board', () => {
    const shared = board([{ id: 't-1', title: 'shared', status: 'open', owner: '' }]);
    const local = (id: string): BoardModel => ({
      ...shared, writer: { id, name: 'same-name' }, folders: [],
      tasks: [{ id: 't-1', title: id, status: 'open', owner: '' }],
    });
    const plan = officePlan([machine('a'), machine('b'), machine('c')], [],
      [shared, local('a'), local('b')], []);
    expect(plan.map(machine => [machine.id, machine.floors[0]?.board, machine.floors[0]?.tasks[0]?.title])).toEqual([
      ['a', '["p","a"]', 'a'], ['b', '["p","b"]', 'b'], ['c', '["p",""]', 'shared'],
    ]);
  });
  it('puts the project\'s locked files on its floors, with their holders (t-3339)', () => {
    const lease = { path: 'src/app.rs', holder: 'acp-chat · mint', holderId: 'a/1', expiresAtMs: 9 };
    const plan = officePlan([machine('a')], [agent('a/1')], [{ ...board(), leases: [lease] }], []);
    expect(plan[0]?.floors[0]?.leases).toEqual([lease]);
    expect(officePlan([machine('a')], [agent('a/1')], [], [])[0]?.floors[0]?.leases ?? []).toEqual([]);
  });
  // Office round 5: one project on two machines shares one board; each floor's agents hold their own tasks.
  it('counts the tasks in progress each agent holds, on its own floor only', () => {
    const claimed = (id: string, ownerId: string): BoardTaskModel => ({ id, title: id, status: 'claimed', owner: ownerId, ownerId });
    const plan = officePlan([machine('a'), machine('b')], [agent('a/1'), agent('b/1')],
      [board([claimed('t-1', 'a/1'), claimed('t-2', 'a/1'), { id: 't-3', title: 't-3', status: 'open', owner: '' }])], []);
    const holders = plan.flatMap((building) => building.floors.flatMap((floor) => floor.agents.map((entry) => [entry.id, entry.held ?? 0])));
    expect(holders).toEqual([['a/1', 2], ['b/1', 0]]);
    expect(plan.map((building) => floorRows(building.floors)[0]?.claimed)).toEqual([2, 0]);
  });
  it('groups the same project across enrolled machines, without merging duplicate hostnames', () => {
    const machines = [machine('a', 'same-name'), machine('b', 'same-name'), machine('c', 'quiet', false)];
    const approval: ApprovalModel = { id: 'b/ok', node: 'b', agentId: 'b/1', agentName: 'agent', action: 'write_file', localId: 'ok', detail: '', expiresAtMs: 0 };
    const plan = officePlan(machines, [
      agent('a/1', { kind: 'codex', terminal: true }), agent('b/1', { kind: 'wrongstack-acp', terminal: false }), agent('b/old', { closed: true }),
      agent('unqualified', { machineId: undefined }),
    ], [board()], [approval]);

    expect(plan.map((m) => [m.id, m.online, m.floors[0]?.projectId, m.floors[0]?.agents.map((a) => [a.id, a.state, a.kind, a.terminal])])).toEqual([
      ['c', false, 'p', []],
      ['a', true, 'p', [['a/1', 'working', 'codex', true]]],
      ['b', true, 'p', [['b/1', 'needs-you', 'wrongstack-acp', false]]],
    ]);
  });

  it('keeps when each machine was last heard from, so an offline building can say how stale it is (t-2536)', () => {
    const plan = officePlan([{ ...machine('a'), lastSeenMs: 5_000 }, { ...machine('b', 'b', false), lastSeenMs: 0 }], [agent('b/1')], [], []);
    expect(plan.map((m) => [m.id, m.online, m.lastSeenMs, m.floors[0]?.agents.map((a) => a.state)])).toEqual([
      ['a', true, 5_000, undefined], ['b', false, 0, ['working']],
    ]);
  });

  it('uses paper inside a building and capsules between buildings, with authenticated endpoints', () => {
    const plan = officePlan([machine('a'), machine('b'), machine('c', 'offline', false)],
      [agent('a/1'), agent('a/2'), agent('b/1'), agent('c/1')], [], []);
    const events = officeActivity(plan, [
      message('a/1', 'a/2'),
      message('a/1', 'b/1'),
      message('a/1', 'b/1', { via: 'b' }),
      message('a/1', '#project'),
      message('a/1', 'c/1'),
    ], []);
    expect(events.map((e) => [e.kind, e.fromMachine, e.toMachine, e.to])).toEqual([
      ['capsule', 'a', 'b', 'b/1'], ['message', 'a', 'a', 'a/2'],
    ]);
  });

  it('keeps the hub-wide recipient of a delivered handoff beside its display name', () => {
    const view = fromSnapshot({
      agents: [{ agentId: 'a/1', nodeId: 'a', running: true, kind: 'codex' }],
      tasks: [{ projectId: 'p', taskId: 't', title: 'Review' }],
      taskHandoffDeliveries: [{ projectId: 'p', taskId: 't', deliveryId: 'h', receiverAgentId: 'a/1', state: agora.v1.TaskHandoffDeliveryState.TASK_HANDOFF_DELIVERY_STATE_DELIVERED }],
    });
    expect(boards(view)[0]?.tasks[0]?.handoffs?.[0]).toMatchObject({ receiverId: 'a/1', receiver: expect.stringMatching(/^codex · /), state: 'delivered' });
  });

  it('resolves an older local task owner only when unique within its project', () => {
    const shared = board([
      { id: 'p/ambiguous', title: 'Ambiguous owner', status: 'claimed', owner: '1', ownerId: '1' },
      { id: 'p/exact', title: 'Explicit owner', status: 'claimed', owner: 'a/1', ownerId: 'a/1',
        handoffs: [{ id: 'h1', receiver: 'Named agent', receiverId: 'a/2', state: 'delivered', acknowledged: false, errorCode: '' }] },
      { id: 'p/local', title: 'Local owner', status: 'claimed', owner: '2', ownerId: '2' },
    ]);
    const plan = officePlan([machine('a'), machine('b')], [agent('a/1'), agent('a/2'), agent('b/1'), agent('b/2', { projectId: 'else' })], [shared], []);
    expect(officeActivity(plan, [], [shared]).map((event) => [event.kind, event.to])).toEqual([['task', 'a/1'], ['task', 'a/2'], ['task', 'a/2']]);
  });
});

// The Office's legibility pass (2026-12-02): every place says what its agents are doing, and every desk what its agent does.
describe('what a place and a desk say', () => {
  it('counts a floor\'s changed files once per workspace (Office round 5)', () => {
    const tiles = new Map([
      ['n/a', { filesChanged: 3, workspace: '/w/proj', workspaceRef: { node: 'n', id: 'proj' } }],
      ['n/b', { filesChanged: 3, workspace: '/w/proj', workspaceRef: { node: 'n', id: 'proj' } }],
      ['n/c', { filesChanged: 2, workspace: '/w/fix' }],
      ['n/d', { filesChanged: 0, workspace: '/w/other' }],
    ]);
    expect(floorChangedFiles([{ id: 'n/a' }, { id: 'n/b' }, { id: 'n/c' }, { id: 'n/d' }, { id: 'n/gone' }], tiles)).toBe(5);
    expect(floorChangedFiles([{ id: 'n/d' }], tiles)).toBe(0);
  });

  it('calls an agent stalled only when it is idle with a task in progress on a machine that is online (audit round 4 Gap 17)', () => {
    const agent = (state: OfficeAgent['state'], assigned?: boolean): OfficeAgent => ({ id: 'n/a', name: 'a', state, assigned });
    expect(stalled(agent('idle', true), true)).toBe(true);
    expect(stalled(agent('idle'), true)).toBe(false);
    expect(stalled(agent('working', true), true)).toBe(false);
    expect(stalled(agent('needs-you', true), true)).toBe(false);
    expect(stalled(agent('idle', true), false)).toBe(false);
  });

  const someone = (state: AgentTileModel['state']) => ({ id: `x/${state}`, name: state, state });

  it('lists a building\'s floors with what each holds, the floors that need you first', () => {
    const task = (id: string, status: BoardTaskModel['status']): BoardTaskModel => ({ id, title: id, status, owner: '' });
    // Office round 5: a floor counts the tasks its own agents hold; floor b is the same project on another machine, whose board's two
    // claimed tasks are held on floor a.
    const floors: OfficeFloor[] = [
      { id: 'a', name: 'a', agents: [{ ...someone('working'), assigned: true, held: 2 }], tasks: [task('t-1', 'claimed'), task('t-2', 'open'), task('t-3', 'claimed')] },
      { id: 'b', name: 'b', agents: [someone('idle')], tasks: [task('t-1', 'claimed'), task('t-2', 'open'), task('t-3', 'claimed')] },
      { id: 'c', name: 'c', agents: [someone('needs-you'), someone('working')], tasks: [task('t-4', 'review')] },
      { id: 'd', name: 'd', agents: [someone('needs-you')], tasks: [task('t-5', 'done')] },
    ];
    const rows = floorRows(floors, new Map([['a', 5], ['c', 9]]));
    expect(rows.map((row) => [row.floor.id, row.counts.needsYou, row.claimed, row.changedMs])).toEqual([
      ['c', 1, 0, 9], ['d', 1, 0, undefined], ['a', 0, 2, 5], ['b', 0, 0, undefined],
    ]);
    expect(rows[2]?.counts).toEqual({ needsYou: 0, working: 1, idle: 0, finished: 0, total: 1 });
    expect(floorRows([])).toEqual([]);
    expect('changedMs' in floorRows(floors)[0]!).toBe(false);
  });

  it('counts the agents that need you, that work, that are idle and that finished', () => {
    const agents = (['needs-you', 'working', 'working', 'idle', 'finished', 'unknown'] as const).map(someone);
    expect(stateCounts(agents)).toEqual({ needsYou: 1, working: 2, idle: 1, finished: 1, total: 6 });
    expect(stateCounts([])).toEqual({ needsYou: 0, working: 0, idle: 0, finished: 0, total: 0 });
    const building = { id: 'b', name: 'b', online: true, floors: [
      { id: 'f1', name: 'f1', agents: [someone('working')], tasks: [] },
      { id: 'f2', name: 'f2', agents: [someone('needs-you'), someone('idle')], tasks: [] },
    ] };
    expect(buildingCounts(building)).toEqual({ needsYou: 1, working: 1, idle: 1, finished: 0, total: 3 });
  });

  // Round 6 close audit gap 4: "idle" on a building's or floor's tag is the Campus's idle (`countsIdle`).
  // A finished agent is counted as finished, never as idle, and an idle agent that holds a task is stalled, not idle.
  it('counts idle as the Campus does: finished agents and agents idle with a task are not idle', () => {
    const laptop = { id: 'laptop', name: 'Laptop', online: true, floors: [{ id: 'f', name: 'f', tasks: [], agents: [
      { ...someone('working'), id: 'w' }, { ...someone('finished'), id: 'f1' }, { ...someone('finished'), id: 'f2' },
      { ...someone('idle'), id: 'held', assigned: true, held: 1 }, { ...someone('idle'), id: 'free' },
    ] }] };
    const counts = buildingCounts(laptop);
    expect(counts).toEqual({ needsYou: 0, working: 1, idle: 1, finished: 2, total: 5 });
    expect(counts.idle).toBe(campusOverview([laptop], [], [], new Map()).idle);
  });

  // t-19511: its figure stays at its desk, and every count still has it, with a task in hand too.
  it('keeps an idle agent whose programs still work at its desk, and counts it as idle', () => {
    const busy = { ...someone('idle'), id: 'busy', background: true as const }, held = { ...busy, id: 'held', assigned: true, held: 1 };
    const laptop = { id: 'laptop', name: 'Laptop', online: true, floors: [{ id: 'f', name: 'f', tasks: [], agents: [busy, held, { ...someone('idle'), id: 'free' }] }] };
    expect([busy, held].map((agent) => onBreak(agent, true))).toEqual([false, false]);
    expect(buildingCounts(laptop)).toEqual({ needsYou: 0, working: 0, idle: 3, finished: 0, total: 3 });
    const campus = campusOverview([laptop], [], [], new Map());
    expect([campus.idle, campus.stalled.length]).toEqual([3, 0]);
    expect(findPlaces(officePlaces([laptop]), '', 'garden').map((place) => place.name)).toHaveLength(1);
  });

  it('names the projects a machine holds, with the agents on each, and leaves workspaces out', () => {
    const floor = (id: string, projectId: string | undefined, name: string, states: OfficeAgent['state'][]): OfficeFloor =>
      ({ id, projectId, name, agents: states.map((state, i) => ({ id: `${id}/${i}`, name: `a${i}`, state })), tasks: [] });
    const building: OfficeBuilding = { id: 'm', name: 'm', online: true, floors: [
      floor('project:b', 'b', 'Beta', ['working', 'idle']),
      floor('workspace:w', undefined, 'scratch', ['working']),
      floor('project:a', 'a', 'Alpha', ['needs-you']),
    ] };
    expect(buildingProjects(building)).toEqual([{ id: 'a', name: 'Alpha', agents: 1 }, { id: 'b', name: 'Beta', agents: 2 }]);
    expect(buildingProjects({ ...building, floors: [] })).toEqual([]);
    const three = [{ id: 'a', name: 'Alpha', agents: 1 }, { id: 'b', name: 'Beta', agents: 2 }, { id: 'c', name: 'Gamma', agents: 3 }];
    expect(projectChips(three)).toEqual({ shown: three.slice(0, 2), more: 1 });
    expect(projectChips(three, 1)).toEqual({ shown: three.slice(0, 1), more: 2 });
    expect(projectChips([])).toEqual({ shown: [], more: 0 });
  });

  it('caps a floor to the labels that matter: needs you, then working, then the rest', () => {
    const agent = (id: string, state: OfficeAgent['state']): OfficeAgent => ({ id, name: id, state });
    const agents = [agent('a', 'idle'), agent('b', 'working'), agent('c', 'needs-you'), agent('d', 'finished'),
      agent('e', 'working'), agent('f', 'idle')];
    const all = officeLabels(agents, 'busiest', 4);
    expect(all.shown.map((entry) => entry.id)).toEqual(['c', 'b', 'e', 'a']);
    expect(all.more).toBe(2);
    expect(officeLabels(agents, 'busiest', 6)).toEqual({ shown: [agents[2], agents[1], agents[4], agents[0], agents[5], agents[3]], more: 0 });
    expect(officeLabels(agents, 'needs-you', 4).shown.map((entry) => entry.id)).toEqual(['c']);
    expect(officeLabels(agents, 'needs-you', 4).more).toBe(0);
    expect(officeLabels(agents, 'none')).toEqual({ shown: [], more: 0 });
    // t-3116: All draws every desk's label in the same order, whatever the cap; a label mode saved before it ("all") stays the busiest four.
    expect(officeLabels(agents, 'every', 4)).toEqual({ shown: [agents[2], agents[1], agents[4], agents[0], agents[5], agents[3]], more: 0 });
    expect(['all', 'every', 'needs-you', 'none', 'busiest', null, 'x'].map(labelModeFrom)).toEqual(['busiest', 'every', 'needs-you', 'none', 'busiest', 'busiest', 'busiest']);
    expect(officeLabels(agents, 'busiest', 0)).toEqual({ shown: [], more: 6 });
    // t-6313 O4: a floor of 30 draws 9 desks; "+N" counts the 21 with no desk too (not for the needs-you choice, whose agents are all
    // drawn, nor none).
    expect(officeLabels(agents, 'busiest', 4, 21).more).toBe(23);
    expect(officeLabels(agents, 'every', 4, 21)).toEqual({ shown: [agents[2], agents[1], agents[4], agents[0], agents[5], agents[3]], more: 21 });
    expect(officeLabels(agents, 'needs-you', 4, 21).more).toBe(0);
    expect(officeLabels(agents, 'none', 4, 21).more).toBe(0);
    expect(officeLabels(agents, 'busiest', 4, -1).more).toBe(2);
  });

  it('tags on a narrow campus the buildings with someone waiting, then the busiest, then the campus\'s order (t-6313 O3)', () => {
    const agent = (id: string, state: OfficeAgent['state']): OfficeAgent => ({ id, name: id, state });
    const host = (id: string, online: boolean, states: OfficeAgent['state'][]): OfficeBuilding =>
      ({ id, name: id, online, floors: [{ id: 'p', name: 'p', tasks: [], agents: states.map((state, i) => agent(`${id}/${i}`, state)) }] });
    const fleet = [host('a', true, ['idle']), host('b', true, ['working', 'working']), host('c', true, ['working']),
      host('d', true, ['needs-you', 'idle']), host('e', false, ['needs-you', 'working', 'working', 'working']), host('f', true, ['idle'])];
    expect([...campusTagged(fleet, 3)]).toEqual(['d', 'b', 'c']);
    // An offline machine's states are unknown: its "needs you" and "working" count for nothing; ties keep the campus's order.
    expect([...campusTagged(fleet, 5)]).toEqual(['d', 'b', 'c', 'a', 'e']);
    expect(campusTagged(fleet, 0).size).toBe(0);
    expect(campusTagged([], 3).size).toBe(0);
  });

  // t-5495: the campus's and a building's tags have their own choice, compact unless the person chose the whole tag or none; a floor's
  // words are not theirs.
  it('reads the campus Labels choice, compact by default', () => {
    expect(['full', 'none', 'compact', null, 'every', 'busiest', 'x'].map(mapLabelModeFrom)).toEqual(['full', 'none', 'compact', 'compact', 'compact', 'compact', 'compact']);
  });

  it('targets the first agent that needs you, on a live machine, floor by floor', () => {
    const floor = (id: string, agents: { id: string; state: OfficeAgent['state'] }[]): OfficeFloor =>
      ({ id, name: id, agents: agents.map(({ id: agentId, state }) => ({ id: agentId, name: agentId, state })), tasks: [] });
    const building: OfficeBuilding = { id: 'm', name: 'm', online: true, floors: [
      floor('alpha', [{ id: 'm/a', state: 'working' }, { id: 'm/b', state: 'needs-you' }]),
      floor('beta', [{ id: 'm/c', state: 'needs-you' }]),
    ] };
    expect(needsYouTarget(building)).toEqual({ machine: 'm', floor: 'alpha', agent: 'm/b' });
    expect(needsYouTarget(building, 'beta')).toEqual({ machine: 'm', floor: 'beta', agent: 'm/c' });
    expect(needsYouTarget({ ...building, online: false })).toBeUndefined();
    expect(needsYouTarget({ ...building, floors: [floor('alpha', [{ id: 'm/a', state: 'idle' }])] })).toBeUndefined();
  });

  it("says the task the agent took, else a chat agent's first line, never a terminal's", () => {
    const task = (overrides: Partial<BoardTaskModel>): BoardTaskModel => ({ id: 't', title: 'Fix the login', status: 'claimed', owner: 'x', ownerId: 'n/a1', ...overrides });
    const chat = { terminal: false, preview: '\n  Running the test suite\nsecond line' };
    expect(agentDoing({ id: 'n/a1' }, [task({})], chat)).toBe('Fix the login');
    // A task in review or done is not what it does now, nor one another agent took.
    expect(agentDoing({ id: 'n/a1' }, [task({ status: 'review' }), task({ ownerId: 'n/a2' })], chat)).toBe('Running the test suite');
    // The board may name the agent by its local id.
    expect(agentDoing({ id: 'n/a1' }, [task({ ownerId: 'a1' })])).toBe('Fix the login');
    expect(agentDoing({ id: 'n/a1' }, [], { terminal: true, preview: '* Reading src/auth.rs… (esc to interrupt)' })).toBeUndefined();
    expect(agentDoing({ id: 'n/a1' }, [], { terminal: false, preview: '' })).toBeUndefined();
    expect(agentDoing({ id: 'n/a1' }, [])).toBeUndefined();
    const long = agentDoing({ id: 'n/a1' }, [task({ title: 'x'.repeat(80) })]);
    expect(long).toHaveLength(44);
    expect(long?.endsWith('…')).toBe(true);
  });

  it('ADR-0161: says what an agent is doing now when it holds no task', () => {
    const task = (overrides: Partial<BoardTaskModel>): BoardTaskModel => ({ id: 't', title: 'Fix the login', status: 'claimed', owner: 'x', ownerId: 'n/a1', ...overrides });
    const activity = { kind: 'edit' as const, path: 'src/auth.rs', tool: '', step: '', cut: false, sinceMs: 0 };
    // Its task first, as before; the line takes the place of the chat preview, and a terminal agent's line shows too.
    expect(agentDoing({ id: 'n/a1' }, [task({})], { terminal: true, preview: '', activity })).toBe('Fix the login');
    expect(agentDoing({ id: 'n/a1' }, [], { terminal: true, preview: '', activity })).toBe('Editing src/auth.rs');
    expect(agentDoing({ id: 'n/a1' }, [], { terminal: false, preview: 'old words', activity })).toBe('Editing src/auth.rs');
    const long = agentDoing({ id: 'n/a1' }, [], { terminal: false, preview: '', activity: { ...activity, path: `crates/${'deep/'.repeat(12)}client.rs` } });
    expect(long?.endsWith('client.rs')).toBe(true);
    expect((long ?? '').length).toBeLessThanOrEqual(44);
  });

  it('says what an agent does on a "Just now" state row only while that state is its own', () => {
    const fix: BoardTaskModel = { id: 't', title: 'Fix the login', status: 'claimed', owner: 'x', ownerId: 'm/a' };
    const plan = (online: boolean, state: OfficeAgent['state'], tasks = [fix]): OfficeBuilding[] => [{ id: 'm', name: 'm', online, floors: [
      { id: 'f', name: 'f', agents: [{ id: 'm/a', name: 'a', state }], tasks },
    ] }];
    const at = { machine: 'm', floor: 'f', agent: 'm/a' };
    expect(stateDoing(plan(true, 'working'), at, 'working')).toBe('Fix the login');
    // A state it has left says nothing of what it does now; nor does an agent that needs you, a machine not reached, or a place unknown.
    expect(stateDoing(plan(true, 'idle'), at, 'working')).toBeUndefined();
    expect(stateDoing(plan(true, 'needs-you'), at, 'needs-you')).toBeUndefined();
    expect(stateDoing(plan(false, 'working'), at, 'working')).toBeUndefined();
    expect(stateDoing(plan(true, 'working'), undefined, 'working')).toBeUndefined();
    expect(stateDoing(plan(true, 'working'), { ...at, floor: 'g' }, 'working')).toBeUndefined();
    // A chat agent with no task says its last words; a terminal's screen is never read.
    const untasked = plan(true, 'working', []);
    expect(stateDoing(untasked, at, 'working', { terminal: false, preview: 'Reading the tests' })).toBe('Reading the tests');
    expect(stateDoing(untasked, at, 'working', { terminal: true, preview: 'Reading the tests' })).toBeUndefined();
    expect(stateDoing(plan(true, 'working'), at, 'working', undefined, 8)).toBe('Fix the…');
  });
});

// Office round 5: a held task's checkpoint under it in the close-up, the holder's own words.
describe('checkpointNote', () => {
  it('takes the first line of the summary with its time, and nothing without a summary', () => {
    expect(checkpointNote({ checkpoint: { summary: '\n  Parser done, tests next\nmore', writtenAtMs: 5_000 } })).toEqual({ text: 'Parser done, tests next', atMs: 5_000 });
    expect(checkpointNote({ checkpoint: { summary: 'x'.repeat(200) } }, 20)?.text).toHaveLength(20);
    expect(checkpointNote({ checkpoint: { summary: 'Only words' } })).toEqual({ text: 'Only words' });
    expect(checkpointNote({ checkpoint: { summary: '  ', writtenAtMs: 5_000 } })).toBeUndefined();
    expect(checkpointNote({})).toBeUndefined();
  });
});

// Office round 5: agents that share a workspace say its changed files once, on the floor, not each on its tag.
describe('sharingWorkspace', () => {
  it('names the agents whose workspace another agent of the floor works in too', () => {
    const tiles = new Map([
      ['a', { workspace: '/p', workspaceRef: { node: 'n', id: 'w1' } }],
      ['b', { workspace: '/p', workspaceRef: { node: 'n', id: 'w1' } }],
      ['c', { workspace: '/p-tree', workspaceRef: { node: 'n', id: 'w2' } }],
      ['d', { workspace: '/q' }], ['e', { workspace: '/q' }], ['f', { workspace: '' }], ['g', { workspace: '' }],
    ]);
    const on = (...ids: string[]) => ids.map((id) => ({ id }));
    expect([...sharingWorkspace(on('a', 'b', 'c', 'd', 'e', 'f', 'g'), tiles)].sort()).toEqual(['a', 'b', 'd', 'e']);
    expect(sharingWorkspace(on('a', 'c'), tiles).size).toBe(0);
  });
});
