// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import type { TaskReviewModel } from '../net/view';
import { BoardReview, BoardReviewContext } from './BoardReview';

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

const review: TaskReviewModel = {
  state: 'pending',
  revision: 1n,
  reportRevision: 1n,
} as unknown as TaskReviewModel;

describe('BoardReview api drop & recovery guard', () => {
  it('resets busy and ignores stale rejections when api drops and recovers while read is in flight', async () => {
    let rejectFirst!: (err: unknown) => void;
    let resolveSecond!: (r: { summary: string }) => void;
    const read = vi
      .fn()
      .mockImplementationOnce(() => new Promise((_, rej) => { rejectFirst = rej; }))
      .mockImplementationOnce(() => new Promise((res) => { resolveSecond = res; }));

    const div = document.createElement('div');
    document.body.appendChild(div);
    const root = createRoot(div);

    await act(async () => {
      root.render(
        <BoardReviewContext.Provider value={{ read }}>
          <BoardReview projectId="p1" taskId="t1" review={review} />
        </BoardReviewContext.Provider>,
      );
    });
    await act(async () => { div.querySelector<HTMLButtonElement>('button')!.click(); });
    expect(read).toHaveBeenCalledTimes(1);

    await act(async () => {
      root.render(
        <BoardReviewContext.Provider value={undefined}>
          <BoardReview projectId="p1" taskId="t1" review={review} />
        </BoardReviewContext.Provider>,
      );
    });
    await act(async () => {
      root.render(
        <BoardReviewContext.Provider value={{ read }}>
          <BoardReview projectId="p1" taskId="t1" review={review} />
        </BoardReviewContext.Provider>,
      );
    });

    const btnAfter = div.querySelector<HTMLButtonElement>('button')!;
    expect(btnAfter.disabled).toBe(false);

    await act(async () => { rejectFirst(new Error('offline')); });
    expect(div.querySelector('[role="alert"]')).toBeNull();

    await act(async () => { btnAfter.click(); });
    expect(read).toHaveBeenCalledTimes(2);

    await act(async () => { resolveSecond({ summary: 'ok' }); });
    await act(async () => { root.unmount(); });
    div.remove();
  });
});
