// @vitest-environment jsdom
import { act, type ContextType } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardReviewContext } from './BoardReview';
import { BoardColumns } from './BoardBody';

// t-10701: the owner chooses several reports in Review and accepts them together, one decision per card at the revision it was chosen at.
// t-11729: or returns them together, each to Backlog; Select all takes only what the filter shows.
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

// t-11729: each report has its box and the column's head selects all, for a person who may decide; nobody else sees a box.
it('gives each report its box and the Review column a Select all, to a person who may decide', () => {
  const api: Api = { read: vi.fn(), decide: vi.fn() };
  render(board([report('t-1'), report('t-2')]), api);
  const all = q<HTMLInputElement>('[data-column="review"] h3 [data-review-batch="all"]');
  expect(all?.getAttribute('aria-label')).toBe(t('board-batch-all', { count: 2 }));
  expect(all?.closest('label')?.textContent).toBe(t('board-batch-all-short'));
  expect(document.querySelectorAll('[data-review-choose]')).toHaveLength(2);
  // Nothing selected yet: no bar.
  expect(q('[data-review-batch-bar]')).toBeNull();
  render(board([report('t-1')]), api);
  expect(q('[data-review-batch="all"]')).not.toBeNull();
  expect(document.querySelectorAll('[data-review-choose]')).toHaveLength(1);
  render(board([report('t-1'), report('t-2')], { frozen: true }), api);
  expect(q('[data-review-batch="all"]')).toBeNull();
  expect(q('[data-review-choose]')).toBeNull();
  render(board([report('t-1'), report('t-2')]), { read: vi.fn() });
  expect(q('[data-review-batch="all"]')).toBeNull();
  expect(q('[data-review-choose]')).toBeNull();
});

it('keeps a card a card: its title opens it and a click on it never selects it', async () => {
  render(board([report('t-1'), report('t-2')]), { read: vi.fn(), decide: vi.fn() });
  expect(q('[data-task-select="p/t-1"]')).not.toBeNull();
  await press('[data-task-id="p/t-1"] [data-task-select]');
  expect(q<HTMLInputElement>('[data-review-choose="p/t-1"]')?.checked).toBe(false);
  expect(q('[data-task-id="p/t-1"]')?.getAttribute('data-selected')).toBe('true');
});

it('selects all and clears from the head box, which is mixed while some are selected', async () => {
  render(board([report('t-1'), report('t-2'), report('t-3')]), { read: vi.fn(), decide: vi.fn() });
  const all = () => q<HTMLInputElement>('[data-review-batch="all"]')!;
  await press('[data-review-choose="p/t-2"]');
  expect(all().checked).toBe(false);
  expect(all().indeterminate).toBe(true);
  await press('[data-review-batch="all"]');
  expect(all().checked).toBe(true);
  expect(all().indeterminate).toBe(false);
  expect([...document.querySelectorAll<HTMLInputElement>('[data-review-choose]')].every((box) => box.checked)).toBe(true);
  expect(q('[data-review-batch-bar]')?.textContent).toContain(t('board-batch-chosen', { count: 3 }));
  await press('[data-review-batch="all"]');
  expect(q('[data-review-batch-bar]')).toBeNull();
  // Ctrl+A inside the column selects all shown, as the head box does.
  await act(async () => { q('[data-task-id="p/t-1"]')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', ctrlKey: true, bubbles: true, cancelable: true })); });
  expect(all().checked).toBe(true);
});

it('selects only the reports the filter shows, and lets a selected one go when the filter hides it', async () => {
  render(board([report('t-1', 1, { title: 'Fix login' }), report('t-2', 1, { title: 'Fix logout' }), report('t-3', 1, { title: 'Docs' })]), { read: vi.fn(), decide: vi.fn() });
  await press('[data-review-choose="p/t-3"]');
  const filter = (value: string) => act(() => {
    const input = q<HTMLInputElement>('[data-board-tools] input')!;
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, value);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
  filter('Fix');
  expect(document.querySelectorAll('[data-review-choose]')).toHaveLength(2);
  expect(q('[data-review-batch-bar]')).toBeNull();
  expect(q('[data-review-batch="all"]')?.getAttribute('aria-label')).toBe(t('board-batch-all', { count: 2 }));
  await press('[data-review-batch="all"]');
  expect(q('[data-review-batch-bar]')?.textContent).toContain(t('board-batch-chosen', { count: 2 }));
  // The confirm lists only the two the filter shows: the hidden one was let go.
  await press('[data-review-batch="accept"]');
  expect([...document.querySelectorAll('[data-review-batch-row]')].map((row) => row.getAttribute('data-review-batch-row'))).toEqual(['t-1', 't-2']);
  await press('[data-review-batch="keep"], .kit-dialog__actions button:not([data-review-batch])');
  filter('');
  expect(q<HTMLInputElement>('[data-review-choose="p/t-3"]')?.checked).toBe(false);
  expect(q('[data-review-batch-bar]')?.textContent).toContain(t('board-batch-chosen', { count: 2 }));
});

it('returns the selected reports in turn, each to Backlog, through the same confirm', async () => {
  const sent: string[] = [];
  const decide = vi.fn(async (request: { taskId?: string | null; decision?: unknown; reportRevision?: unknown }) => { sent.push(`${request.taskId}@${String(request.reportRevision)}:${String(request.decision)}`); });
  render(board([report('t-1', 4), report('t-2', 7), report('t-3')]), { read: vi.fn(), decide });
  await press('[data-review-choose="p/t-1"]');
  await press('[data-review-choose="p/t-2"]');
  expect(q('[data-review-batch="return"]')?.textContent).toBe(t('board-batch-return', { count: 2 }));
  await press('[data-review-batch="return"]');
  const confirm = q('[data-review-batch-dialog="confirm"]')!;
  expect(confirm.textContent).toContain(t('board-batch-return-confirm-title', { count: 2 }));
  expect(confirm.textContent).toContain(t('board-batch-return-note-done', { count: 2 }));
  expect(confirm.textContent).not.toContain(t('board-batch-note-waits'));
  expect(decide).not.toHaveBeenCalled();
  await press('[data-review-batch="go"]');
  await settle();
  // Each at its own report revision, the decision Return (agora.v1.TaskReviewDecision RETURN = 2).
  const RETURN = '2';
  expect(sent).toEqual([`t-1@4:${RETURN}`, `t-2@7:${RETURN}`]);
  expect(q('[data-review-batch-dialog="result"]')?.textContent).toContain(t('board-batch-return-result-all'));
});

it('accepts the chosen reports in turn, keeps a stale one chosen and says why', async () => {
  const sent: string[] = [];
  const decide = vi.fn(async (request: { taskId?: string | null; reportRevision?: unknown }) => {
    sent.push(`${request.taskId}@${String(request.reportRevision)}`);
    if (request.taskId === 't-2') throw Object.assign(new Error('task.review_stale'), { code: 'task.review_stale' });
  });
  const tasks = [report('t-1'), report('t-2'), report('t-3'), report('t-4')];
  render(board(tasks), { read: vi.fn(), decide });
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
  await press('[data-review-batch="all"]');
  await press('[data-review-batch="accept"]');
  await press('[data-review-batch="go"]');
  await settle();
  expect(decideLocal.mock.calls.map(call => (call as unknown[])[0])).toEqual(['n1', 'n1']);
  expect(q('[data-review-batch-dialog="result"]')?.textContent).toContain(t('board-batch-result-all'));
});

it('accepts with Accept and returns with Return from the same selection, each at its own report', async () => {
  const sent: string[] = [];
  const decide = vi.fn(async (request: { taskId?: string | null; decision?: unknown; reportRevision?: unknown }) => { sent.push(`${request.taskId}@${String(request.reportRevision)}:${String(request.decision)}`); });
  const tasks = [report('t-1', 3), report('t-2', 5)];
  render(board(tasks), { read: vi.fn(), decide });
  await press('[data-review-batch="all"]');
  await press('[data-review-batch="accept"]');
  expect(q('[data-review-batch="go"]')?.getAttribute('data-review-batch-kind')).toBe('accept');
  await press('.kit-dialog__actions button:not([data-review-batch])');
  expect(q('[data-review-batch-dialog]')).toBeNull();
  await press('[data-review-batch="return"]');
  expect(q('[data-review-batch="go"]')?.getAttribute('data-review-batch-kind')).toBe('return');
  await press('[data-review-batch="go"]');
  await settle();
  expect(sent).toEqual(['t-1@3:2', 't-2@5:2']);
  sent.length = 0;
  render(board([report('t-3', 9)]), { read: vi.fn(), decide });
  await press('[data-review-batch="close"]');
  await press('[data-review-choose="p/t-3"]');
  await press('[data-review-batch="accept"]');
  await press('[data-review-batch="go"]');
  await settle();
  // ACCEPT = 1.
  expect(sent).toEqual(['t-3@9:1']);
});

it('sends each decision once, however fast Go is pressed twice (agent-249, G1)', async () => {
  let release!: () => void;
  const gate = new Promise<void>((resolve) => { release = resolve; });
  const sent: string[] = [];
  const decide = vi.fn(async (request: { taskId?: string | null }) => { sent.push(String(request.taskId)); await gate; });
  render(board([report('t-1'), report('t-2')]), { read: vi.fn(), decide });
  await press('[data-review-batch="all"]');
  await press('[data-review-batch="accept"]');
  const go = q<HTMLButtonElement>('[data-review-batch="go"]')!;
  await act(async () => {
    go.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
    go.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true }));
  });
  release();
  await settle();
  expect(sent).toEqual(['t-1', 't-2']);
  expect(q('[data-review-batch-dialog="result"]')?.textContent).toContain(t('board-batch-result-all'));
});

// t-18637: the second click of a double click falls on whatever the first one opened under the pointer.
it('accepts nothing when a double click on Accept lands on the confirm of the dialog it opened', async () => {
  const api: Api = { read: vi.fn(), decide: vi.fn(async () => {}) };
  render(board([report('t-1'), report('t-2')]), api);
  await press('[data-review-batch="all"]');
  await press('[data-review-batch="accept"]', { detail: 1 });
  await press('[data-review-batch="go"]', { detail: 2 });
  await settle();
  expect(api.decide).not.toHaveBeenCalled();
  await act(async () => { await new Promise(r => setTimeout(r, 650)); });
  await press('[data-review-batch="go"]', { detail: 1 });
  await settle();
  expect(api.decide).toHaveBeenCalledTimes(2);
});
