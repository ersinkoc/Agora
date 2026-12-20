// @vitest-environment jsdom
// ADR-0195 (t-12065): on a machine's own board a report in Review whose task waits (a dependency open again) shows Accept waiting only
// where that machine keeps the rule (`board.review_deps.v1`); a machine without it, and a card that does not wait, accept as before.
import { act, type ContextType } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { BoardEditApi } from '../net/boardEdit';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { BoardReviewContext } from './BoardReview';
import { BoardEditContext } from './BoardTaskDetails';
import { BoardColumns } from './BoardView';

const card = (id: string, extra: Partial<BoardTaskModel> = {}): BoardTaskModel =>
  ({ id: `p/${id}`, taskId: id, title: `Task ${id}`, status: 'review', owner: 'agent-1', review: { revision: 1, reportRevision: 1, state: 'pending' }, ...extra });
const machineBoard = (tasks: BoardTaskModel[]): BoardModel =>
  ({ projectId: 'p', project: 'Local', shared: false, reviewEnabled: true, writer: { id: 'n1', name: 'Laptop' }, folders: [], leases: [], tasks });

type Review = NonNullable<ContextType<typeof BoardReviewContext>>;
let host: HTMLDivElement;
let root: Root;
beforeEach(() => { vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

async function shown(task: BoardTaskModel, machine: BoardEditApi | undefined) {
  const review: Review = { read: vi.fn(), decide: vi.fn(), readLocal: vi.fn(async () => ({ summary: 'Checked' })), decideLocal: vi.fn(async () => undefined) };
  await act(async () => {
    root.render(<BoardEditContext.Provider value={{ machine: () => machine }}><BoardReviewContext.Provider value={review}>
      <BoardColumns board={machineBoard([task])} />
    </BoardReviewContext.Provider></BoardEditContext.Provider>);
  });
  const open = [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent === t('board-review-read'));
  if (open) await act(async () => { open.click(); });
  for (let i = 0; i < 5; i++) await act(async () => { await new Promise((r) => setTimeout(r, 0)); });
  const accept = [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent === t('board-review-accept'));
  return { accept, reason: host.querySelector('[data-review-waits]'), review };
}

const readTask = vi.fn(async () => ({ dependsOn: ['t-1'] }));

it('greys Accept on a machine\'s own board where the machine keeps the rule, and says which task to accept first', async () => {
  const { accept, reason } = await shown(card('t-2', { fields: { waits: true } }), { reviewDeps: true, read: readTask });
  expect(accept?.getAttribute('aria-disabled')).toBe('true');
  expect(reason).not.toBeNull();
});

it('leaves Accept as it was on a machine that does not keep the rule, and on a card that does not wait', async () => {
  const without = await shown(card('t-2', { fields: { waits: true } }), { read: readTask });
  expect(without.accept?.getAttribute('aria-disabled')).toBeNull();
  expect(without.reason).toBeNull();
  const notWaiting = await shown(card('t-3'), { reviewDeps: true, read: readTask });
  expect(notWaiting.accept?.getAttribute('aria-disabled')).toBeNull();
  expect(notWaiting.reason).toBeNull();
});

it('keeps the old wait of a machine board\'s `waitsOnReview`, whatever the machine offers', async () => {
  const { accept } = await shown(card('t-4', { fields: { waitsOnReview: true } }), { read: readTask });
  expect(accept?.getAttribute('aria-disabled')).toBe('true');
});
