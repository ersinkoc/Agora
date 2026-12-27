// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { fixedFlowSource } from '../flows/flowDemo';
import { FlowContext } from '../flows/flowSource';
import type { TaskFlowRun } from '../flows/flow';
import { BoardReview, BoardReviewContext } from './BoardReview';
import { BoardColumns } from './BoardView';
import { HomeMain } from '../shell/HomeQueue';
import { homeReviewItem } from '../net/homeQueue';
import type { BoardModel } from '../net/view';
import type { PlaceProps } from '../shell/place';

const source = fixedFlowSource('p', Date.UTC(2026, 11, 11));
const flow = source.flow('p')!;
const review = { revision: 1, reportRevision: 43, state: 'pending' as const };
let root: Root, host: HTMLDivElement;
afterEach(() => { if (root) act(() => root.unmount()); host?.remove(); setLanguage('en'); });
const byText = (text: string) => [...host.querySelectorAll('button')].find((b) => b.textContent === text)!;
async function shown(run: TaskFlowRun, unknown = false, flowSource = source) {
  const decide = vi.fn(async (_request: unknown) => {});
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  await act(async () => root.render(<FlowContext.Provider value={unknown ? { ...source, flow: () => undefined, flows: () => [] } : flowSource}>
    <BoardReviewContext.Provider value={{ read: async () => ({ summary: 'Developer report' }), decide }}>
      <BoardReview projectId="p" taskId="t-12" review={review} flowKey="p" flowRun={run} />
    </BoardReviewContext.Provider>
  </FlowContext.Provider>));
  return decide;
}
const runAt = (kind: 'wait' | 'check' | 'ask', state: TaskFlowRun['state'] = 'waiting'): TaskFlowRun => ({
  name: flow.name, sha: flow.sha, stepId: flow.flow!.steps.find((s) => s.kind === kind)!.id, loopCount: 0, state,
});

it.each(['wait', 'check'] as const)('warns beside the report while the flow is at %s, and permits one fresh acceptance', async (kind) => {
  const decide = await shown(runAt(kind));
  expect(host.querySelector('[data-review-flow]')?.textContent).toContain('The flow hasn’t asked for your decision on this report yet.');
  expect(host.querySelector('[data-review-flow]')?.textContent).toContain('Step ');
  await act(async () => byText(t('board-review-read')).click());
  const accept = byText(t('board-review-accept'));
  expect(accept.disabled).toBe(false);
  expect(accept.getAttribute('aria-disabled')).not.toBe('true');
  expect(accept.getAttribute('aria-describedby')).toBe(host.querySelector('[data-review-flow]')!.id);
  await act(async () => { accept.click(); accept.click(); });
  expect(decide).toHaveBeenCalledTimes(1);
  expect(decide.mock.calls[0]?.[0]).toMatchObject({ taskId: 't-12', reportRevision: 43 });
});

it('distinguishes the review the flow asks for from an early report', async () => {
  await shown(runAt('ask'));
  expect(host.querySelector('[data-review-flow]')?.textContent).toBe('The flow is waiting for your review.');
});

it('also recognizes a Wait for the person’s review decision as ready', async () => {
  const current = structuredClone(flow), step = current.flow!.steps.find((s) => s.kind === 'wait')!;
  if (step.kind !== 'wait') throw new Error('wait fixture');
  step.on = 'review_decided';
  await shown(runAt('wait'), false, { ...source, flow: () => current });
  expect(host.querySelector('[data-review-flow]')?.textContent).toBe('The flow is waiting for your review.');
});

it('explains a pause and gives an honest unknown-step fallback', async () => {
  await shown({ ...runAt('check', 'paused'), pausedWhy: 'lost' });
  expect(host.querySelector('[data-review-flow]')?.textContent).toContain(t('flow-pause-lost'));
  act(() => root.unmount()); host.remove();
  await shown(runAt('check'), true);
  expect(host.querySelector('[data-review-flow]')?.textContent).toContain('This window does not know which step the flow is at.');
  expect(host.querySelector('[data-review-flow]')?.textContent).not.toContain('Check:');
});

it('does not warn about a flow run that has ended', async () => {
  await shown(runAt('check', 'ended'));
  expect(host.querySelector('[data-review-flow]')).toBeNull();
});

it.each(['board', 'home', 'batch'] as const)('shows the live flow warning at the decision in %s', async (place) => {
  const task = { id: 'p/t-12', taskId: 't-12', title: 'Developer report', status: 'review' as const, owner: 'Dev', review, flowRun: runAt('check', 'running') };
  const board: BoardModel = { projectId: 'p', project: 'p', shared: true, reviewEnabled: true, tasks: [task], folders: [], leases: [] };
  const decide = vi.fn(async (_request: unknown) => {});
  const api = { read: async () => ({ summary: 'Developer report' }), decide };
  const props = { state: { fleet: [], machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [board], projects: [], now: 0, link: 'live' },
    actions: {}, nav: { place: 'home', item: homeReviewItem(task.id), go: vi.fn() }, host: {}, sources: {} } as unknown as PlaceProps;
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  act(() => root.render(<FlowContext.Provider value={source}><BoardReviewContext.Provider value={api}>
    {place === 'home' ? <HomeMain {...props} /> : <BoardColumns board={board} />}
  </BoardReviewContext.Provider></FlowContext.Provider>));
  let within: ParentNode = host;
  if (place === 'batch') {
    await act(async () => host.querySelector<HTMLInputElement>('[data-review-choose]')!.click());
    await act(async () => document.querySelector<HTMLButtonElement>('[data-review-batch="accept"]')!.click());
    within = document.querySelector('[data-review-batch-dialog="confirm"]')!;
  }
  expect(within.querySelector('[data-review-flow]')?.textContent).toContain('Step 4: Check: cargo test.');
  expect(decide).not.toHaveBeenCalled();
});
