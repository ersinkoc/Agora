// @vitest-environment jsdom
// ADR-0195 (t-10995): a report in Review on a task that builds on one not accepted yet: Accept stays focusable and readable, says which
// task to accept first, and sends nothing; without the wait it accepts as before.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { TaskReviewModel } from '../net/view';
import { BoardReview, BoardReviewContext } from './BoardReview';

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;

const review = { state: 'pending', revision: 1n, reportRevision: 1n } as unknown as TaskReviewModel;

async function shown(props: { waits?: boolean; blockedBy?: () => Promise<string | undefined> }) {
  const read = vi.fn(async () => ({ summary: 'Checked' }));
  const decide = vi.fn(async () => undefined);
  const div = document.createElement('div');
  document.body.appendChild(div);
  const root = createRoot(div);
  await act(async () => {
    root.render(<BoardReviewContext.Provider value={{ read, decide }}>
      <BoardReview projectId="p" taskId="t-12" review={review} {...props} />
    </BoardReviewContext.Provider>);
  });
  await act(async () => { div.querySelector<HTMLButtonElement>('button')!.click(); });
  const accept = [...div.querySelectorAll<HTMLButtonElement>('button')].find(b => b.textContent === t('board-review-accept'))!;
  return { div, root, decide, accept };
}

describe('Accept on a task that waits for a review (ADR-0195)', () => {
  beforeEach(() => setLanguage('en'));

  it('names the task to accept first, ties it to Accept, and sends nothing when pressed', async () => {
    const blockedBy = vi.fn(async () => 't-7');
    const { div, root, decide, accept } = await shown({ waits: true, blockedBy });
    const reason = div.querySelector('[data-review-waits]')!;
    expect(reason.textContent).toBe(t('board-review-accept-first', { id: 't-7' }));
    expect(accept.getAttribute('aria-disabled')).toBe('true');
    expect(accept.disabled).toBe(false);
    expect(accept.getAttribute('aria-describedby')).toBe(reason.id);
    expect(blockedBy).toHaveBeenCalledTimes(1);
    await act(async () => { accept.click(); });
    expect(decide).not.toHaveBeenCalled();
    await act(async () => { root.unmount(); });
    div.remove();
  });

  it('says it without a number when the task it waits for is not known', async () => {
    const { div, root, accept } = await shown({ waits: true, blockedBy: async () => undefined });
    expect(div.querySelector('[data-review-waits]')!.textContent).toBe(t('board-review-accept-first-any'));
    expect(accept.getAttribute('aria-disabled')).toBe('true');
    await act(async () => { root.unmount(); });
    div.remove();
  });

  it('accepts as before when nothing waits', async () => {
    const { div, root, decide, accept } = await shown({});
    expect(div.querySelector('[data-review-waits]')).toBeNull();
    expect(accept.getAttribute('aria-disabled')).toBeNull();
    await act(async () => { accept.click(); });
    expect(decide).toHaveBeenCalledTimes(1);
    await act(async () => { root.unmount(); });
    div.remove();
  });
});
