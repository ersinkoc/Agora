import { describe, expect, it } from 'vitest';
import Long from 'long';
import { agora } from '../gen/agora.js';
import { applyEvent, boardKey, boards, fromSnapshot } from './view';
import { teamKey } from './team';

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
