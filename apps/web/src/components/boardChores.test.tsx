// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardModel, BoardTaskModel } from '../net/view';
import { ALL_TASKS, choreTasks, lanesOf, matches } from './boardChores';
import { COLUMN_PAGE } from './boardColumns';
import { BoardColumns } from './BoardView';

// ADR-0096 decision 6: the board's own chores (filter, sort, group), plain code over the board's data in this window; nothing is sent.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const task = (id: string, title: string, status: BoardTaskModel['status'] = 'open', owner = ''): BoardTaskModel => ({ id: `p/${id}`, taskId: id, title, status, owner });
const tasks = [
  task('1', 'Write the release notes'),
  task('2', 'Port the parser', 'claimed', 'codex · teal'),
  task('3', 'écrire la doc', 'done', 'claude · amber'),
  task('4', 'Fix task 10', 'claimed', 'claude · amber'),
  task('5', 'Fix task 9'),
];

describe('the chores', () => {
  it('filters on every word, in the title or the agent that holds it, any case and accent; hidden characters do not hide a match', () => {
    expect(choreTasks(tasks, { ...ALL_TASKS, text: 'FIX' }).map((t) => t.taskId)).toEqual(['4', '5']);
    expect(choreTasks(tasks, { ...ALL_TASKS, text: 'amber fix' }).map((t) => t.taskId)).toEqual(['4']);
    expect(choreTasks(tasks, { ...ALL_TASKS, text: 'ecrire' }).map((t) => t.taskId)).toEqual(['3']);
    expect(matches(task('9', 'Re‮lease'), 'release')).toBe(true);
    expect(choreTasks(tasks, { ...ALL_TASKS, text: '   ' })).toHaveLength(5);
    // A subtask is found by its parent task's title too.
    expect(matches({ ...task('7', 'Tests'), parent: { title: 'Port the parser' } }, 'parser')).toBe(true);
  });
  it('sorts as added, newest first or by title (numbers in order), never changing the board', () => {
    const copy = [...tasks];
    expect(choreTasks(tasks, { ...ALL_TASKS, sort: 'newest' }).map((t) => t.taskId)).toEqual(['5', '4', '3', '2', '1']);
    expect(choreTasks(tasks, { ...ALL_TASKS, sort: 'title' }).map((t) => t.taskId)).toEqual(['3', '5', '4', '2', '1']);
    expect(tasks).toEqual(copy);
  });
  it('groups by column (three, always) or by agent (nobody first, then each agent by name)', () => {
    expect(lanesOf(tasks, ALL_TASKS).map((l) => [l.id, l.total])).toEqual([['col:backlog', 2], ['col:doing', 2], ['col:done', 1]]);
    // ADR-0125: a board that reviews tasks has its Review column, and keeps it while a filter hides every task in review.
    expect(lanesOf(tasks, ALL_TASKS, {}, true).map((l) => l.id)).toEqual(['col:backlog', 'col:doing', 'col:review', 'col:done']);
    const reviewed = [...tasks, task('6', 'Check the build', 'review', 'codex · teal')];
    expect(lanesOf(reviewed, { ...ALL_TASKS, text: 'parser' }).map((l) => [l.id, l.total]))
      .toEqual([['col:backlog', 0], ['col:doing', 1], ['col:review', 0], ['col:done', 0]]);
    // By agent, a task in review stays with the agent that holds it.
    expect(lanesOf(reviewed, { ...ALL_TASKS, group: 'agent' }).find((l) => l.by === 'agent' && l.agent === 'codex · teal')!.cards.map((c) => c.taskId))
      .toEqual(['2', '6']);
    const byAgent = lanesOf(tasks, { ...ALL_TASKS, group: 'agent' });
    expect(byAgent.map((l) => [l.by === 'agent' ? l.agent : '', l.cards.map((c) => c.taskId)])).toEqual([['', ['1', '5']], ['claude · amber', ['3', '4']], ['codex · teal', ['2']]]);
  });
  it('pages a long lane as the columns do, after the filter', () => {
    const many = Array.from({ length: COLUMN_PAGE + 30 }, (_, i) => task(`${i}`, i % 2 ? `odd ${i}` : `even ${i}`));
    const [backlog] = lanesOf(many, ALL_TASKS);
    expect([backlog!.total, backlog!.cards.length]).toEqual([COLUMN_PAGE + 30, COLUMN_PAGE]);
    expect(lanesOf(many, ALL_TASKS, { 'col:backlog': COLUMN_PAGE + 30 })[0]!.cards).toHaveLength(COLUMN_PAGE + 30);
    expect(lanesOf(many, { ...ALL_TASKS, text: 'odd' })[0]!.total).toBe((COLUMN_PAGE + 30) / 2);
  });
});

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

describe('the board\'s tools', () => {
  const board: BoardModel = { projectId: 'p', project: 'shop', folders: [], tasks, leases: [] };
  const typeInto = (el: HTMLInputElement, value: string) => act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
  });
  const radio = (group: string, name: string) => [...host.querySelectorAll(`[role=radiogroup][aria-label="${group}"] [role=radio]`)].find((r) => r.textContent === name) as HTMLElement;
  const cards = () => [...host.querySelectorAll('[data-task-id]')].map((c) => c.getAttribute('data-task-id'));

  it('filters, says how many match, and clears from the empty state', () => {
    act(() => root.render(<BoardColumns board={board} />));
    const input = host.querySelector('input[type=search]') as HTMLInputElement;
    expect(input.getAttribute('aria-label')).toBe('Filter tasks');
    typeInto(input, 'fix');
    expect(cards()).toEqual(['p/5', 'p/4']); // Backlog, then Doing
    expect(host.querySelector('[data-board-tools] [role=status]')?.textContent).toBe('2 of 5 tasks');
    typeInto(input, 'nothing like this');
    expect(host.textContent).toContain('No task matches');
    act(() => { [...host.querySelectorAll('button')].find((b) => b.textContent === 'Clear the filter')!.click(); });
    expect(cards()).toHaveLength(5);
  });

  it('groups by agent with a lane per agent, each card saying its column', () => {
    act(() => root.render(<BoardColumns board={board} />));
    act(() => radio('Group', 'Agent').click());
    const lanes = [...host.querySelectorAll('[data-lane]')].map((l) => l.getAttribute('data-lane'));
    expect(lanes).toEqual(['-', 'claude · amber', 'codex · teal']);
    expect(host.querySelector('[data-lane="-"] h3')?.textContent).toContain('Nobody yet');
    expect(host.querySelector('[data-lane="claude · amber"] [data-task-id="p/3"]')?.textContent).toContain('Done');
    act(() => radio('Sort', 'Newest').click());
    expect(cards()[0]).toBe('p/5');
  });

  it('a task in review says its column when grouped by agent, and another board starts unfiltered', () => {
    const reviewed: BoardModel = { ...board, reviewEnabled: true, tasks: [...tasks, task('6', 'Check the build', 'review', 'codex · teal')] };
    act(() => root.render(<BoardColumns board={reviewed} />));
    expect([...host.querySelectorAll('[data-column]')].map((c) => c.getAttribute('data-column'))).toEqual(['backlog', 'doing', 'review', 'done']);
    act(() => radio('Group', 'Agent').click());
    expect(host.querySelector('[data-lane="codex · teal"] [data-task-id="p/6"]')?.textContent).toContain('Review');
    typeInto(host.querySelector('input[type=search]') as HTMLInputElement, 'build');
    act(() => root.render(<BoardColumns board={{ ...board, projectId: 'q' }} />));
    expect((host.querySelector('input[type=search]') as HTMLInputElement).value).toBe('');
    expect(host.querySelector('[data-lane]')).toBeNull();
    expect(cards()).toHaveLength(5);
  });
});
