// @vitest-environment jsdom
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { BoardEditApi } from '../net/boardEdit';
import { giveAsk } from '../net/give';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { AgentTasks } from './AgentTasks';
import { BoardReviewContext } from './BoardReview';
import { BoardEditContext } from './boardContexts';
import { GiveContext, type GiveApi } from './GiveTask';
import { FlowContext } from '../flows/flowSource';

(globalThis as Record<string, unknown>).IS_REACT_ACT_ENVIRONMENT = true;
const agent = { id: 'desk/agent-1', name: 'claude · teal', state: 'working', since: 1, kind: 'claude', projectId: 'p' } as AgentTileModel;
const task = (n: number, status: BoardTaskModel['status'], more: Partial<BoardTaskModel> = {}): BoardTaskModel =>
  ({ id: `p/t-${n}`, taskId: `t-${n}`, title: `task ${n}`, status, owner: agent.name, ownerId: agent.id, ...more });
const board = (...tasks: BoardTaskModel[]) => ({ projectId: 'p', project: 'shop', folders: [], leases: [], shared: true, tasks }) as unknown as BoardModel;
const review = { revision: 1, reportRevision: 1, state: 'pending' } as unknown as BoardTaskModel['review'];
const NOW = 1_000_000;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.restoreAllMocks(); });
const reviews = { read: async () => ({ summary: 'Checked' }), decide: async () => undefined } as never;
const draw = (b: BoardModel, wrap: (node: ReactNode) => ReactNode = (n) => n) => act(() => root.render(wrap(<AgentTasks agent={agent} boards={[b]} now={NOW} />)));
const groups = () => [...host.querySelectorAll<HTMLElement>('[data-agent-tasks]')].map((g) => g.dataset.agentTasks);
const button = (name: string) => [...host.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent) === name);

describe('an agent\'s Tasks view (t-15999)', () => {
  it('puts what waits for the person first, and says when a card was taken', () => {
    draw(board(task(1, 'claimed', { claimAt: NOW - 5_000 }), task(2, 'review', { review }), task(3, 'done')), (n) => <BoardReviewContext.Provider value={reviews}>{n}</BoardReviewContext.Provider>);
    expect(groups()).toEqual(['review', 'now', 'done']);
    expect(host.querySelector('[data-agent-tasks="now"]')?.textContent).toContain(t('agent-tasks-just-now'));
  });

  it('decides a report in place, and opens an address the report names', async () => {
    const decide = vi.fn(async () => undefined);
    const read = vi.fn(async () => ({ summary: 'Checked', refs: ['https://example.com/shop/pull/7', 'javascript:alert(1)', 'src/basket.ts'] }));
    draw(board(task(2, 'review', { review })), (n) => <BoardReviewContext.Provider value={{ read, decide } as never}>{n}</BoardReviewContext.Provider>);
    await act(async () => button(t('board-review-read'))!.click());
    expect([...host.querySelectorAll('a')].map((a) => a.getAttribute('href'))).toEqual(['https://example.com/shop/pull/7']);
    expect(host.textContent).toContain('src/basket.ts');
    await act(async () => button(t('board-review-accept'))!.click());
    expect(decide).toHaveBeenCalledTimes(1);
  });

  it('offers no decision where the window may not decide', async () => {
    draw(board(task(2, 'review', { review })), (n) => <BoardReviewContext.Provider value={{ read: async () => ({ summary: 'Checked' }) } as never}>{n}</BoardReviewContext.Provider>);
    await act(async () => button(t('board-review-read'))!.click());
    expect(button(t('board-review-accept'))).toBeUndefined();
    expect(groups()).toEqual(['judged']);
    expect(host.textContent).toContain(t('agent-tasks-judged'));
  });

  it('asks for the person only at the step of a flow that is theirs', () => {
    const steps = [{ id: 'check', kind: 'check', argv: ['make'], dir: '', timeoutS: 60, env: [], next: { to: 1 } }, { id: 'ask', kind: 'ask', on: 'review', next: { to: 0 } }];
    const flow = { sha: 'ab', bindings: [], flow: { name: 'lead', slots: [], steps } };
    const source = { offered: () => true, flow: () => flow, version: 1 } as never;
    const at = (stepId: string, state = 'waiting', sha = 'ab') => {
      draw(board(task(2, 'review', { review, flowRun: { name: 'lead', sha, stepId, loopCount: 0, state } as never })), (n) =>
        <BoardReviewContext.Provider value={reviews}><FlowContext.Provider value={source}>{n}</FlowContext.Provider></BoardReviewContext.Provider>);
      return groups()[0];
    };
    expect([at('ask'), at('check', 'running'), at('ask', 'paused'), at('ask', 'waiting', 'cd'), at('check', 'ended')]).toEqual(['review', 'judged', 'judged', 'judged', 'review']);
  });

  it('offers the waiting cards when none is open, those marked To do first, through the ordinary question', () => {
    const ask = vi.spyOn(giveAsk, 'ask').mockImplementation(() => undefined);
    const open = (n: number, stage?: number) => task(n, 'open', { owner: '', ownerId: undefined, ...(stage ? { fields: { stage } as never } : {}) });
    const b = board(open(1), open(2, 1), { ...open(3), fields: { waits: true } as never });
    const offers = b.tasks.map((x) => ({ key: x.id, projectId: 'p', taskId: x.taskId ?? '', project: 'shop', title: x.title, agentId: agent.id }));
    draw(b, (n) => <GiveContext.Provider value={{ agents: [agent], machines: [], send: async () => ({ ok: true, queued: false }), tasksFor: () => offers } as GiveApi}>{n}</GiveContext.Provider>);
    expect([...host.querySelectorAll('[data-agent-tasks="offers"] li')].map((x) => x.querySelector('.agent-task__title')?.textContent)).toEqual(['task 2', 'task 1']);
    act(() => button(t('agent-tasks-give-label', { title: 'task 2' }))!.click());
    expect(ask).toHaveBeenCalledWith(offers[1]);
  });

  it('says how to give it a card when nothing waits', () => {
    draw(board());
    expect(host.textContent).toContain(t('agent-tasks-empty-none'));
    expect(groups()).toEqual([]);
  });

  it('opens a card\'s details over the agent, and stays when it closes', async () => {
    const api = { read: async () => ({ taskId: 't-1', title: 'task 1' }) } as unknown as BoardEditApi;
    draw(board(task(1, 'claimed')), (n) => <BoardEditContext.Provider value={api}>{n}</BoardEditContext.Provider>);
    await act(async () => host.querySelector<HTMLButtonElement>('[data-agent-task-open]')!.click());
    expect(document.querySelector('[data-board-task-dialog]')).not.toBeNull();
    await act(async () => { document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(document.querySelector('[data-board-task-dialog]')).toBeNull();
    expect(host.querySelector('[data-agent-task-open]')).not.toBeNull();
  });

  it('shows five finished cards, and all of them when asked', () => {
    draw(board(...[1, 2, 3, 4, 5, 6, 7].map((n) => task(n, 'done'))));
    expect(host.querySelectorAll('[data-agent-tasks="done"] li')).toHaveLength(5);
    act(() => button(t('agent-tasks-show-all', { count: 7 }))!.click());
    expect(host.querySelectorAll('[data-agent-tasks="done"] li')).toHaveLength(7);
  });
});
