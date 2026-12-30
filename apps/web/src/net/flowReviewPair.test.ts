import { describe, expect, it } from 'vitest';
import Long from 'long';
import { agora } from '../gen/agora.js';
import { applyEvent, boards, fromSnapshot } from './view';
import { reviewQueue } from './homeQueue';
import { choiceOf } from '../components/reviewAccept';

const pending = { state: agora.v1.TaskReviewState.TASK_REVIEW_STATE_PENDING, reportRevision: Long.UONE };
const projectId = 'shop';
const work = { projectId, taskId: 't-1', title: 'Work', review: pending };
const report = { ...work, taskId: 't-2', reviews: 't-1', fields: { createdBy: 'flow' } };

describe('a single decision for a flow review', () => {
  it.each(['', 'alpha'])('leaves both reports readable but asks only on the work (writer %s)', localBoardNodeId => {
    const view = fromSnapshot({
      localReviewBoards: localBoardNodeId ? [{ nodeId: localBoardNodeId, projectId, revision: Long.UONE, state: agora.v1.LocalTaskBoardState.LOCAL_TASK_BOARD_STATE_WRITABLE }] : [],
      tasks: [work, report].map(t => ({ ...t, localBoardNodeId })),
    });
    const all = boards(view);
    const cards = all.flatMap(b => b.tasks);
    expect(cards.filter(c => c.status === 'review')).toHaveLength(2);
    expect(reviewQueue(all).map(e => e.task.taskId)).toEqual(['t-1']);
    const second = cards.find(c => c.taskId === 't-2')!;
    expect(second.review?.reviews).toBe('t-1');
    expect(choiceOf(second)).toBeUndefined();
  });

  it('keeps the review independent until the work arrives from the same machine', () => {
    const v = fromSnapshot({ tasks: [work] });
    const upsert = (row: typeof work, pos: number) => applyEvent(v, pos, {
      producerId: 'alpha', body: 'localTaskBoardChanged',
      localTaskBoardChanged: { projectId, revision: Long.fromNumber(pos), upsert: row },
    });
    upsert(report, 1);
    expect(reviewQueue(boards(v)).map(e => e.task.taskId)).toContain('t-2');
    upsert(work, 2);
    expect(reviewQueue(boards(v)).map(e => e.task.taskId)).not.toContain('t-2');
  });

  it('updates an already open window on the shared writer’s event', () => {
    const v = fromSnapshot({ tasks: [work, { ...report, reviews: undefined }] });
    expect(reviewQueue(boards(v))).toHaveLength(2);
    applyEvent(v, 1, { producerId: 'hub', body: 'taskChanged', taskChanged: { projectId, taskId: 't-2', title: 'Work', reviews: 't-1' } });
    expect(reviewQueue(boards(v))).toHaveLength(1);
    v.reviews.delete('shop/t-1');
    expect(reviewQueue(boards(v)).map(e => e.task.taskId)).toEqual(['t-2']);
  });

  it.each(['', 'alpha'])('never asks again between the two changes on return or acceptance (%s)', localBoardNodeId => {
    const states = agora.v1.TaskReviewState;
    for (const state of [states.TASK_REVIEW_STATE_ACCEPTED, states.TASK_REVIEW_STATE_RETURNED]) {
      const v = fromSnapshot({
        localReviewBoards: localBoardNodeId ? [{ nodeId: localBoardNodeId, projectId, revision: Long.UONE,
          state: agora.v1.LocalTaskBoardState.LOCAL_TASK_BOARD_STATE_WRITABLE }] : [],
        tasks: [work, report].map(t => ({ ...t, localBoardNodeId })),
      });
      const seen = () => reviewQueue(boards(v)).map(e => e.task.taskId);
      expect(seen()).toEqual(['t-1']);
      let pos = 1;
      for (const row of [report, work]) {
        const review = { ...pending, state };
        const done = row === report || state === states.TASK_REVIEW_STATE_ACCEPTED;
        if (localBoardNodeId) {
          applyEvent(v, ++pos, { producerId: localBoardNodeId, body: 'localTaskBoardChanged',
            localTaskBoardChanged: { projectId, revision: Long.fromNumber(2), upsert: { ...row, review, done } } });
        } else {
          applyEvent(v, ++pos, { producerId: 'hub', body: 'taskChanged', taskChanged: { ...row, done } });
          expect(seen()).not.toContain('t-2');
          applyEvent(v, ++pos, { producerId: 'hub', body: 'taskReviewChanged',
            taskReviewChanged: { projectId, taskId: row.taskId, review } });
        }
        expect(seen()).toEqual(row === report ? ['t-1'] : []);
      }
    }
  });

  it('keeps independent decisions for missing, foreign, self and agent links or archived work', () => {
    for (const other of [{ ...report, reviews: 't-2' }, { ...report, reviews: 't-3' }, { ...report, fields: { createdBy: 'agent-1' } }]) {
      const v = fromSnapshot({ tasks: [work, other, { ...work, projectId: 'elsewhere', taskId: 't-3' }] });
      expect(reviewQueue(boards(v))).toHaveLength(3);
    }
    const v = fromSnapshot({ tasks: [{ ...work, fields: { archived: true } }, report] });
    expect(reviewQueue(boards(v)).some(e => e.task.taskId === 't-2')).toBe(true);
  });
});
