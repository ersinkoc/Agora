import { describe, expect, it } from 'vitest';
import Long from 'long';
import { agora } from '../gen/agora.js';
import { applyEvent, boardKey, boards, fromSnapshot } from './view';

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
});
