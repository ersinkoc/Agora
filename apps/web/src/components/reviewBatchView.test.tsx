// @vitest-environment jsdom
import { act, type ContextType } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardReviewContext } from './BoardReview';
import { BoardColumns } from './BoardView';

// t-10701: the owner chooses several reports in Review and accepts them together, one decision per card at the revision it was chosen at.
const report = (id: string, revision = 1, extra: Partial<BoardTaskModel> = {}): BoardTaskModel =>
  ({ id: `p/${id}`, taskId: id, title: `Task ${id}`, status: 'review', owner: 'agent-1', review: { revision, reportRevision: revision, state: 'pending' }, ...extra });
const board = (tasks: BoardTaskModel[], extra: Partial<BoardModel> = {}): BoardModel =>
  ({ projectId: 'p', project: 'Release', shared: true, reviewEnabled: true, folders: [], leases: [], tasks, ...extra });

type Api = NonNullable<ContextType<typeof BoardReviewContext>>;
let host: HTMLDivElement;
let root: Root;
beforeEach(() => { vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

const render = (model: BoardModel, api?: Api) =>
  act(() => root.render(<BoardReviewContext.Provider value={api}><BoardColumns board={model} /></BoardReviewContext.Provider>));
const q = <E extends Element = HTMLElement>(s: string) => document.querySelector<E>(s);
const press = async (s: string, init?: MouseEventInit) => {
  await act(async () => { q<HTMLElement>(s)!.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ...init })); await new Promise(r => setTimeout(r, 0)); });
};
const settle = () => act(async () => { for (let i = 0; i < 5; i++) await new Promise(r => setTimeout(r, 0)); });

it('is offered on the Review column to a person who may decide, with two or more reports waiting', () => {
  const api: Api = { read: vi.fn(), decide: vi.fn() };
  render(board([report('t-1'), report('t-2')]), api);
  expect(q('[data-column="review"] [data-review-batch="choose"]')?.textContent).toBe(t('board-batch-choose'));
  render(board([report('t-1')]), api);
  expect(q('[data-review-batch="choose"]')).toBeNull();
  render(board([report('t-1'), report('t-2')], { frozen: true }), api);
  expect(q('[data-review-batch="choose"]')).toBeNull();
  render(board([report('t-1'), report('t-2')]), { read: vi.fn() });
  expect(q('[data-review-batch="choose"]')).toBeNull();
});

it('accepts the chosen reports in turn, keeps a stale one chosen and says why', async () => {
  const sent: string[] = [];
  const decide = vi.fn(async (request: { taskId?: string | null; reportRevision?: unknown }) => {
    sent.push(`${request.taskId}@${String(request.reportRevision)}`);
    if (request.taskId === 't-2') throw Object.assign(new Error('task.review_stale'), { code: 'task.review_stale' });
  });
  const tasks = [report('t-1'), report('t-2'), report('t-3'), report('t-4')];
  render(board(tasks), { read: vi.fn(), decide });
  await press('[data-review-batch="choose"]');
  expect(document.querySelectorAll('[data-review-choose]')).toHaveLength(4);
  await press('[data-review-choose="p/t-1"]');
  await press('[data-review-choose="p/t-3"]', { shiftKey: true });
  expect(q('[data-review-batch-bar]')?.textContent).toContain(t('board-batch-chosen', { count: 3 }));
  expect(q<HTMLInputElement>('[data-review-choose="p/t-4"]')?.checked).toBe(false);
  await press('[data-review-batch="accept"]');
  expect(q('[data-review-batch-dialog="confirm"]')?.textContent).toContain(t('board-batch-confirm-title', { count: 3 }));
  expect(document.querySelectorAll('[data-review-batch-row]')).toHaveLength(3);
  expect(decide).not.toHaveBeenCalled();
  await press('[data-review-batch="go"]');
  await settle();
  expect(sent).toEqual(['t-1@1', 't-2@1', 't-3@1']);
  expect(q('[data-review-batch-dialog="result"]')?.textContent).toContain(t('board-batch-result-title', { done: 2, total: 3 }));
  // t-10983: Close, the result's own button, has the focus that Accept had (Accept and Stop are gone).
  expect(document.activeElement).toBe(q('[data-review-batch="close"]'));
  expect(q('[data-review-batch-row="t-2"]')?.textContent).toContain(t('board-batch-why-stale'));
  // A changed report is news, not a failure: its reason is muted, never the risk red a failed decision gets (t-10753).
  const reason = [...(q('[data-review-batch-row="t-2"]')?.querySelectorAll('span') ?? [])].find((s) => s.textContent === t('board-batch-why-stale'));
  expect(reason?.classList.contains('text-muted')).toBe(true);
  expect(reason?.classList.contains('text-risk')).toBe(false);
  // The board moves on: the two accepted leave Review, and Close leaves the stale one chosen.
  render(board([report('t-2'), report('t-4')]), { read: vi.fn(), decide });
  await press('[data-review-batch="close"]');
  expect(q('[data-review-batch-dialog]')).toBeNull();
  expect(q<HTMLInputElement>('[data-review-choose="p/t-2"]')?.checked).toBe(true);
  expect(q('[data-review-batch-bar]')?.textContent).toContain(t('board-batch-chosen', { count: 1 }));
});

it('never sends a report that changed after it was chosen', async () => {
  const decide = vi.fn(async () => {});
  render(board([report('t-1'), report('t-2')]), { read: vi.fn(), decide });
  await press('[data-review-batch="choose"]');
  await press('[data-review-batch="all"]');
  await press('[data-review-batch="accept"]');
  render(board([report('t-1'), report('t-2', 2)]), { read: vi.fn(), decide });
  await press('[data-review-batch="go"]');
  await settle();
  expect(decide).toHaveBeenCalledTimes(1);
  expect(q('[data-review-batch-row="t-2"]')?.textContent).toContain(t('board-batch-why-stale'));
});

it('signs and sends a machine board\'s decision to its writer', async () => {
  const decideLocal = vi.fn(async () => {});
  render(board([report('t-1'), report('t-2')], { shared: false, writer: { id: 'n1', name: 'laptop' } }), { read: vi.fn(), readLocal: vi.fn(), decideLocal });
  await press('[data-review-batch="choose"]');
  await press('[data-review-batch="all"]');
  await press('[data-review-batch="accept"]');
  await press('[data-review-batch="go"]');
  await settle();
  expect(decideLocal.mock.calls.map(call => (call as unknown[])[0])).toEqual(['n1', 'n1']);
  expect(q('[data-review-batch-dialog="result"]')?.textContent).toContain(t('board-batch-result-all'));
});
