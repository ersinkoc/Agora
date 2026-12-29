import { describe, expect, it } from 'vitest';
import Long from 'long';
import { agora } from '../gen/agora.js';
import { applyEvent, boardKey, boards, fromSnapshot, projectBoard, shown } from './view';
import { blockedByFlow } from '../flows/flow';
import { teamBoard, teamKey } from './team';
import { teamRequest } from './teamActions';

const states = agora.v1.LocalTaskBoardState;
const writable = states.LOCAL_TASK_BOARD_STATE_WRITABLE;
const promoted = states.LOCAL_TASK_BOARD_STATE_PROMOTED;
const revision = Long.fromString('9007199254740993', true);
const p = 'github.com/owner/repo#root';
const task = (title: string) => ({ taskId: 't-1', title });
const event = (producerId: string, change: agora.v1.LocalTaskBoardChanged.$Properties) => ({
  producerId,
  body: 'localTaskBoardChanged' as const,
  localTaskBoardChanged: { projectId: p, ...change },
});

describe('node-local Review projection', () => {
  it('hides only the forgotten writer’s board until it connects again', () => {
    const writers = ['alpha', 'beta'];
    const view = fromSnapshot({
      nodes: writers.map(nodeId => ({ nodeId, online: false })),
      localReviewBoards: writers.map(nodeId => ({ nodeId, projectId: p, revision, state: writable })),
      tasks: writers.map(localBoardNodeId => ({ projectId: p, localBoardNodeId, ...task(localBoardNodeId) })),
    });
    const titles = () => boards(shown(view)).map(b => b.tasks[0]?.title);
    expect(titles()).toEqual(writers);
    applyEvent(view, 1, { producerId: 'hub', body: 'nodeForgotten', nodeForgotten: { nodeId: 'alpha' } });
    expect(titles()).toEqual(['beta']);
    applyEvent(view, 2, { producerId: 'hub', body: 'nodeLink', nodeLink: { nodeId: 'alpha', up: true, generation: 2 } });
    expect(titles()).toEqual(writers);
  });

  it('keeps the shared card and two local writers distinct across snapshot, overflow and promotion', () => {
    const view = fromSnapshot({
      pos: 8,
      localReviewBoards: [{ nodeId: 'alpha', projectId: p, revision, state: writable }],
      tasks: [
        { projectId: p, ...task('shared') },
        { projectId: p, localBoardNodeId: 'alpha', ...task('alpha') },
      ],
    });
    applyEvent(view, 8, event('beta', { revision, state: writable }));
    applyEvent(view, 8, event('beta', { revision, upsert: task('beta') }));
    const [alpha, beta] = [...(view.localReviewBoards?.values() ?? [])];
    expect(view.tasks.get(`${p}/t-1`)?.title).toBe('shared');
    expect(alpha?.tasks.get('t-1')?.title).toBe('alpha');
    expect(beta?.tasks.get('t-1')?.title).toBe('beta');
    let models = boards(view);
    expect(new Set(models.map(boardKey)).size).toBe(3);
    expect(models.map(board => [board.writer?.id, board.tasks[0]?.title])).toEqual([
      [undefined, 'shared'], ['alpha', 'alpha'], ['beta', 'beta'],
    ]);

    applyEvent(view, 9, event('alpha', { revision: revision.subtract(1), upsert: task('stale') }));
    expect(alpha?.tasks.get('t-1')?.title).toBe('alpha');
    applyEvent(view, 10, event('alpha', { revision: revision.add(1), state: promoted }));
    applyEvent(view, 11, event('alpha', { revision: revision.add(2), upsert: task('late') }));
    expect(alpha?.tasks.size).toBe(0);
    expect(beta?.tasks.get('t-1')?.title).toBe('beta');
    expect(view.tasks.get(`${p}/t-1`)?.title).toBe('shared');
    models = boards(view);
    expect(models.map(board => board.writer?.id)).toEqual([undefined, 'beta']);
  });

  it('reads a card the machine\'s own flow blocked as the flow\'s, as on the hub\'s board, and one an agent gave back as the agent\'s (t-17230)', () => {
    const fields = (by: string) => ({ stage: 1, releaseReason: 'blocked', releasedBy: by });
    const view = fromSnapshot({
      pos: 8,
      localReviewBoards: [{ nodeId: 'alpha', projectId: p, revision, state: writable }],
      tasks: [{ projectId: p, ...task('from the start'), localBoardNodeId: 'alpha', fields: fields('alpha/flow') }],
    });
    const card = (id: string) => boards(view).find(board => board.writer?.id === 'alpha')!.tasks.find(row => row.taskId === id)!;
    expect(blockedByFlow(card('t-1'))).toBe(true);
    applyEvent(view, 9, event('alpha', { revision: revision.add(1), upsert: { taskId: 't-2', title: 'later', fields: fields('alpha/flow') } }));
    expect(blockedByFlow(card('t-2'))).toBe(true);
    applyEvent(view, 10, event('alpha', { revision: revision.add(2), upsert: { taskId: 't-2', title: 'later', fields: fields('alpha/agent-3') } }));
    expect(blockedByFlow(card('t-2'))).toBe(false);
    expect(card('t-2').fields?.releasedBy).toBe('alpha/agent-3');
  });

  it('drops a machine\'s team once its board is handed over to the hub, and keeps the hub\'s and another machine\'s (t-3134)', () => {
    const leader = (node: string) => [{ agent: { nodeId: node, agentId: 'agent-1', firstRunId: new Uint8Array(16).fill(1) }, role: agora.v1.TeamRole.TEAM_ROLE_LEADER }];
    const view = fromSnapshot({
      pos: 8,
      localReviewBoards: [{ nodeId: 'alpha', projectId: p, revision, state: writable }, { nodeId: 'beta', projectId: p, revision, state: writable }],
      team: [
        { projectId: p, localBoardNodeId: 'alpha', teamVersion: 3, members: leader('alpha') },
        { projectId: p, localBoardNodeId: 'beta', teamVersion: 2, members: leader('beta') },
      ],
    });
    expect(view.teams?.get(teamKey(p, 'alpha'))?.version).toBe('3');

    applyEvent(view, 9, event('alpha', { revision: revision.add(1), state: promoted }));
    expect(view.teams?.has(teamKey(p, 'alpha'))).toBe(false);
    // A late change of the handed-over team, as the machine said it, does not bring it back.
    applyEvent(view, 10, { producerId: 'alpha', body: 'teamChanged' as const,
      teamChanged: { projectId: p, localBoardNodeId: 'alpha', teamVersion: 4, upserted: leader('alpha') } });
    expect(view.teams?.has(teamKey(p, 'alpha'))).toBe(false);
    // The hub's board now writes the team; another machine's own board and team are not touched.
    applyEvent(view, 11, { producerId: 'hub', body: 'teamChanged' as const, teamChanged: { projectId: p, teamVersion: 1, upserted: leader('alpha') } });
    expect(view.teams?.get(teamKey(p, ''))?.members.map(m => m.identity.node)).toEqual(['alpha']);
    expect(view.teams?.get(teamKey(p, 'beta'))?.version).toBe('2');
    applyEvent(view, 12, { producerId: 'beta', body: 'teamChanged' as const,
      teamChanged: { projectId: p, localBoardNodeId: 'beta', teamVersion: 3, upserted: leader('beta') } });
    expect(view.teams?.get(teamKey(p, 'beta'))?.version).toBe('3');

    // A window that opens after the hand-over: a snapshot still naming the machine's team next to its handed-over board leaves it out.
    const later = fromSnapshot({
      pos: 20,
      localReviewBoards: [{ nodeId: 'alpha', projectId: p, revision: revision.add(1), state: promoted }],
      team: [{ projectId: p, localBoardNodeId: 'alpha', teamVersion: 3, members: leader('alpha') }, { projectId: p, teamVersion: 1, members: leader('alpha') }],
    });
    expect(later.teams?.has(teamKey(p, 'alpha'))).toBe(false);
    expect(later.teams?.get(teamKey(p, ''))?.version).toBe('1');
  });
});

describe('the team of a project on its machine\'s board for the team alone (Review off, t-2981)', () => {
  const q = 'github.com/owner/plain#root';
  const leader = (node: string) => [{ agent: { nodeId: node, agentId: 'agent-1', firstRunId: new Uint8Array(16).fill(1) }, role: agora.v1.TeamRole.TEAM_ROLE_LEADER }];
  const identity = { node: 'alpha', agent: 'agent-2', firstRun: '02'.repeat(16) };
  const hubCopy = (view: ReturnType<typeof fromSnapshot>) => boards(view).find(b => b.projectId === q && !b.writer);

  it('shows that team on the hub\'s copy of the board, and sends its changes to that machine at the version shown', () => {
    const view = fromSnapshot({ pos: 3, tasks: [{ projectId: q, ...task('plain') }], team: [{ projectId: q, localBoardNodeId: 'alpha', teamVersion: 4, members: leader('alpha') }] });
    const board = hubCopy(view);
    expect(board?.writer).toBeUndefined();
    expect(board?.teamWriter).toBe('alpha');
    const target = board && teamBoard(board);
    expect(target).toEqual({ projectId: q, writer: { id: 'alpha' } });
    const team = view.teams?.get(teamKey(q, target?.writer?.id));
    expect(team?.members.map(m => m.role)).toEqual(['leader']);
    const { node, body } = teamRequest(target ?? { projectId: q }, team, { kind: 'role', role: 'developer', identity });
    expect(node).toBe('alpha');
    expect(Long.fromValue(body.teamRoleSet?.expectedTeamVersion as Long).toString()).toBe('4');
    // The machine's next change is shown at once.
    applyEvent(view, 4, { producerId: 'alpha', body: 'teamChanged' as const,
      teamChanged: { projectId: q, localBoardNodeId: 'alpha', teamVersion: 5, upserted: [{ agent: { nodeId: 'alpha', agentId: 'agent-2', firstRunId: new Uint8Array(16).fill(2) }, role: agora.v1.TeamRole.TEAM_ROLE_DEVELOPER }] } });
    expect(view.teams?.get(teamKey(q, hubCopy(view)?.teamWriter ?? ''))?.version).toBe('5');
  });

  it('keeps the hub\'s team on the hub\'s copy, and before any team sends the first change to the hub', () => {
    const none = fromSnapshot({ pos: 3, tasks: [{ projectId: q, ...task('plain') }] });
    expect(hubCopy(none)?.teamWriter).toBeUndefined();
    expect(teamBoard(hubCopy(none) ?? { projectId: q })).toEqual({ projectId: q });
    // A machine's team left over next to the hub's (the project became shared): the hub's wins.
    const both = fromSnapshot({ pos: 3, tasks: [{ projectId: q, ...task('plain') }], team: [
      { projectId: q, localBoardNodeId: 'alpha', teamVersion: 4, members: leader('alpha') }, { projectId: q, teamVersion: 2, members: leader('alpha') }] });
    expect(hubCopy(both)?.teamWriter).toBeUndefined();
    // Two machines' teams: the window does not guess.
    const two = fromSnapshot({ pos: 3, tasks: [{ projectId: q, ...task('plain') }], team: [
      { projectId: q, localBoardNodeId: 'alpha', teamVersion: 4, members: leader('alpha') }, { projectId: q, localBoardNodeId: 'beta', teamVersion: 1, members: leader('beta') }] });
    expect(hubCopy(two)?.teamWriter).toBeUndefined();
  });

  it('offers the Team tab only on the machine\'s own board once the window shows it', () => {
    const view = fromSnapshot({ pos: 3, tasks: [{ projectId: q, ...task('plain') }], team: [{ projectId: q, localBoardNodeId: 'alpha', teamVersion: 4, members: leader('alpha') }] });
    expect(hubCopy(view)?.teamWriter).toBe('alpha');
    applyEvent(view, 4, { producerId: 'alpha', body: 'localTaskBoardChanged' as const, localTaskBoardChanged: { projectId: q, revision, state: writable } });
    const models = boards(view).filter(b => b.projectId === q);
    expect(models.map(b => [b.writer?.id, b.teamWriter])).toEqual([[undefined, null], ['alpha', undefined]]);
    expect(models.map(b => teamBoard(b)?.writer?.id)).toEqual([undefined, 'alpha']);
    expect(teamBoard(models[0]!)).toBeUndefined();
  });

  it('keeps a held card\'s checkpoint and last hand-on, and drops the checkpoint once the card is done (t-3205)', () => {
    const checkpoint = { summary: 'parser done', claimRevision: 4, holderAgentId: 'a' };
    const lastTransfer = { by: 'owner', fromAgentId: 'alpha/w', toAgentId: 'alpha/a', claimRevision: 3 };
    const view = fromSnapshot({
      pos: 8,
      localReviewBoards: [{ nodeId: 'alpha', projectId: p, revision, state: writable }],
      tasks: [{ projectId: p, localBoardNodeId: 'alpha', taskId: 't-1', title: 'held', claimedByAgentId: 'alpha/a', checkpoint, lastTransfer }],
    });
    let card = boards(view).find(board => board.writer?.id === 'alpha')?.tasks[0];
    expect(card?.checkpoint).toEqual(checkpoint);
    expect(card?.lastTransfer).toEqual(lastTransfer);
    applyEvent(view, 9, event('alpha', { revision: revision.add(1), upsert: { taskId: 't-1', title: 'held', claimedByAgentId: 'alpha/a', done: true, checkpoint, lastTransfer } }));
    card = boards(view).find(board => board.writer?.id === 'alpha')?.tasks[0];
    expect(card?.checkpoint).toBeUndefined();
    expect(card?.lastTransfer).toEqual(lastTransfer);
  });

  it('shows a card\'s place in its machine\'s flow from the row, and drops it once the row carries none (t-6003 S3b-3c)', () => {
    const flowRun = {
      name: 'checked', flowSha256: new Uint8Array(32).fill(0xab), stepId: 'tests', loopCount: 1,
      lastNote: 'The tests failed.', state: agora.v1.TaskFlowRunState.TASK_FLOW_RUN_STATE_RUNNING,
    };
    const view = fromSnapshot({ pos: 8, localReviewBoards: [{ nodeId: 'alpha', projectId: p, revision, state: writable }] });
    applyEvent(view, 9, event('alpha', { revision: revision.add(1), upsert: { taskId: 't-1', title: 'work', claimedByAgentId: 'alpha/a', flowRun } }));
    let card = boards(view).find(board => board.writer?.id === 'alpha')?.tasks[0];
    expect(card?.flowRun).toEqual({ name: 'checked', sha: 'ab'.repeat(32), stepId: 'tests', loopCount: 1, lastNote: 'The tests failed.', state: 'running' });
    applyEvent(view, 10, event('alpha', { revision: revision.add(2), upsert: { taskId: 't-1', title: 'work', claimedByAgentId: 'alpha/a' } }));
    card = boards(view).find(board => board.writer?.id === 'alpha')?.tasks[0];
    expect(card?.flowRun).toBeUndefined();
  });
});

describe('a machine board that holds the project\'s team alone stands in for the project (t-6238)', () => {
  const q = 'github.com/owner/plain#root';
  const checkout = (nodeId: string) => ({ checkoutId: `c-${nodeId}`, nodeId, projectId: q, path: `/home/${nodeId}/plain` });
  const local = (nodeId: string, teamOnly?: boolean) => ({ nodeId, projectId: q, revision, state: writable, ...(teamOnly ? { teamOnly } : {}) });
  const of = (view: ReturnType<typeof fromSnapshot>) => boards(view).filter((b) => b.projectId === q);

  it('is the project\'s one board when the hub\'s copy holds nothing: Review off, the copy\'s held files with it', () => {
    const view = fromSnapshot({ pos: 3, checkouts: [checkout('alpha')], localReviewBoards: [local('alpha', true)],
      worktrees: [{ worktreeId: 'w', checkoutId: 'c-alpha', path: '/x', branch: 'b' }],
      agents: [{ agentId: 'alpha/a1', nodeId: 'alpha', worktreeId: 'w', kind: 'claude', running: true }],
      leases: [{ agentId: 'alpha/a1', path: 'src/x.rs', expiresAtMs: 9000 }],
      tasks: [{ projectId: q, localBoardNodeId: 'alpha', ...task('team work') }] });
    const models = of(view);
    expect(models.map((b) => [b.writer?.id, b.teamOnly, b.reviewEnabled])).toEqual([['alpha', true, false]]);
    expect(models[0]?.leases.map((l) => l.path)).toEqual(['src/x.rs']);
    expect(projectBoard(models, q)?.tasks.map((t) => t.title)).toEqual(['team work']);
    // A card's change leaves the flag; the machine's next state statement without it (Review turned on) makes it a Review board.
    applyEvent(view, 4, event('alpha', { projectId: q, revision, upsert: { taskId: 't-2', title: 'more' } }));
    expect(of(view).map((b) => b.teamOnly)).toEqual([true]);
    applyEvent(view, 5, event('alpha', { projectId: q, revision: Long.fromString('9007199254740994', true), state: writable }));
    expect(of(view).map((b) => [b.writer?.id, b.reviewEnabled])).toEqual([[undefined, undefined], ['alpha', true]]);
    expect(projectBoard(of(view), q)?.writer).toBeUndefined();
  });

  it('leaves the hub\'s copy in front when it holds cards, and stands nothing in for two machines\' boards', () => {
    const cards = fromSnapshot({ pos: 3, checkouts: [checkout('alpha')], localReviewBoards: [local('alpha', true)],
      tasks: [{ projectId: q, ...task('on the hub') }] });
    expect(of(cards).map((b) => b.writer?.id)).toEqual([undefined, 'alpha']);
    expect(projectBoard(of(cards), q)?.writer).toBeUndefined();
    const two = fromSnapshot({ pos: 3, checkouts: [checkout('alpha'), checkout('beta')], localReviewBoards: [local('alpha', true), local('beta', true)] });
    expect(of(two).map((b) => b.writer?.id)).toEqual([undefined, 'alpha', 'beta']);
    expect(projectBoard(of(two), q)?.writer).toBeUndefined();
  });

  it('keeps today\'s two boards for an older machine\'s board, which says nothing of its team', () => {
    const view = fromSnapshot({ pos: 3, checkouts: [checkout('alpha')], localReviewBoards: [local('alpha')] });
    expect(of(view).map((b) => [b.writer?.id, b.reviewEnabled, b.teamOnly])).toEqual([[undefined, undefined, undefined], ['alpha', true, undefined]]);
    expect(projectBoard(of(view), q)?.writer).toBeUndefined();
  });

  it('maps a person-finished machine-board row ("owner" role marker) to review.byPerson without exposing "owner" (t-6360)', () => {
    const view = fromSnapshot({
      pos: 8,
      localReviewBoards: [local('alpha', true)],
      tasks: [{
        projectId: q,
        localBoardNodeId: 'alpha',
        taskId: 't-owner',
        title: 'Owner finished',
        review: {
          reportRevision: 1,
          state: agora.v1.TaskReviewState.TASK_REVIEW_STATE_PENDING,
          reportingAgentId: '',
          reportedByUserId: 'owner',
        },
      }],
    });
    const card = boards(view).find((b) => b.projectId === q && b.writer?.id === 'alpha')?.tasks[0];
    expect(card?.status).toBe('review');
    expect(card?.owner).toBe('');
    expect(card?.review).toEqual({ revision: 1, reportRevision: 1, state: 'pending', byPerson: true });
    expect(JSON.stringify(card?.review)).not.toContain('owner');
  });
});

it('reads the reason on a paused local card', () => {
  const view = fromSnapshot({ pos: 8, localReviewBoards: [{ nodeId: 'alpha', projectId: p, revision, state: writable }] });
  const flowRun = { name: 'checked', flowSha256: new Uint8Array(32), stepId: 'tests',
    state: agora.v1.TaskFlowRunState.TASK_FLOW_RUN_STATE_PAUSED, pausedWhy: 'start' };
  applyEvent(view, 9, event('alpha', { revision: revision.add(1), upsert: { taskId: 't-1', title: 'work', flowRun } }));
  expect(boards(view).find(board => board.writer?.id === 'alpha')?.tasks[0]?.flowRun?.pausedWhy).toBe('start');
});
