import { replaceHidden } from '../net/hidden';
import type { BoardTaskModel } from '../net/view';
import { OWNER_MAX, TITLE_MAX, columnsOf, pageOf, plain, type ColumnId } from './boardColumns';

// ADR-0096 decision 6 (step 3): the board chores the window does itself, with no agent and no model: filter, sort and group the tasks it
// already has. Plain code over the board's data, in this window only: nothing is sent, nothing is stored on the board, and no task changes.
// Pure: no I/O, no state. The board's data has no times and no dependencies, so "newest" is the order the window learnt of the tasks, and
// nothing here can say a task is stale or blocked by another.
export type BoardSort = 'added' | 'newest' | 'title';
export type BoardGroup = 'column' | 'agent' | 'machine';
export interface BoardQuery { text: string; sort: BoardSort; group: BoardGroup; agent?: string; machine?: string }
export const BOARD_SORTS: readonly BoardSort[] = ['added', 'newest', 'title'];
export const BOARD_GROUPS: readonly BoardGroup[] = ['column', 'agent', 'machine'];
export const ALL_TASKS: BoardQuery = { text: '', sort: 'added', group: 'column' };
// A filter longer than this is cut: it is matched against short, cut task text anyway.
export const FILTER_MAX = 120;

const fold = (s: string) => s.toLocaleLowerCase().normalize('NFKD').replace(/\p{M}/gu, '');
// The text a filter looks in: hidden characters taken out (a card shows them as marks; one put inside a word must not hide it from the
// filter), cut to a bound as the card cuts it.
const bare = (s: string, max: number) => replaceHidden(s.slice(0, max * 4), '');

/** Whether a task matches the filter: every word of it, in the task's title, its parent task's title, or the agent or machine name, in any case and with or without accents. */
export function matches(task: BoardTaskModel, text: string): boolean {
  const words = fold(text.slice(0, FILTER_MAX)).split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const hay = fold(`${bare(task.title, TITLE_MAX * 2)} ${bare(task.parent?.title ?? '', TITLE_MAX)} ${bare(task.owner, OWNER_MAX)} ${bare(task.machine?.name ?? '', OWNER_MAX)}`);
  return words.every((w) => hay.includes(w));
}

/** The tasks that match, in the order asked for. `added` is the board's own order (as the window learnt of them). */
export function choreTasks(tasks: readonly BoardTaskModel[], q: BoardQuery): BoardTaskModel[] {
  const kept = tasks.filter((task) => matches(task, q.text)
    && (!q.agent || identity(task, 'agent').id === q.agent)
    && (!q.machine || identity(task, 'machine').id === q.machine));
  if (q.sort === 'newest') return kept.reverse();
  if (q.sort === 'title') {
    const title = (task: BoardTaskModel) => plain(task.title, TITLE_MAX);
    return kept.map((task, i) => ({ task, i, key: title(task) }))
      .sort((a, b) => a.key.localeCompare(b.key, undefined, { sensitivity: 'base', numeric: true }) || a.i - b.i).map((x) => x.task);
  }
  return kept;
}

type GroupedBy = Exclude<BoardGroup, 'column'>;
export interface BoardIdentity { id: string; name: string }

function identity(task: BoardTaskModel, by: GroupedBy): BoardIdentity {
  if (by === 'machine') return task.machine ?? { id: '', name: '' };
  return task.status === 'open' ? { id: '', name: '' } : { id: task.ownerId || task.owner, name: task.owner };
}

const compareNames = (a: BoardIdentity, b: BoardIdentity) =>
  a.name.localeCompare(b.name, undefined, { sensitivity: 'base', numeric: true }) || a.id.localeCompare(b.id);

export function filterChoices(tasks: readonly BoardTaskModel[], q: BoardQuery, by: GroupedBy): BoardIdentity[] {
  const values = new Map<string, BoardIdentity>();
  const other = by === 'agent' ? 'machine' : 'agent';
  for (const task of tasks) {
    const item = identity(task, by);
    if (item.id && (item.id === q[by] || (!q[other] || identity(task, other).id === q[other]) && matches(task, q.text))) {
      values.set(item.id, item);
    }
  }
  return [...values.values()].sort(compareNames);
}

/** A lane has its own count and page, whether it groups by status, agent or machine. */
export type Lane = { id: string; total: number; cards: BoardTaskModel[] } & (
  { by: 'column'; column: ColumnId } | { by: 'agent'; agent: string } | { by: 'machine'; machine: BoardIdentity }
);

export function lanesOf(tasks: readonly BoardTaskModel[], q: BoardQuery, shown: Readonly<Record<string, number>> = {}, review = false, revealId?: string): Lane[] {
  const list = choreTasks(tasks, q);
  if (q.group === 'column') {
    const byColumn: Partial<Record<ColumnId, number>> = {};
    for (const [k, v] of Object.entries(shown)) if (k.startsWith('col:')) byColumn[k.slice(4) as ColumnId] = v;
    return columnsOf(list, byColumn, review || tasks.some((t) => t.status === 'review'), revealId)
      .map((c) => ({ id: `col:${c.id}`, by: 'column', column: c.id, total: c.total, cards: c.cards }));
  }
  const by = new Map<string, { group: BoardIdentity; tasks: BoardTaskModel[] }>();
  for (const task of list) {
    const group = identity(task, q.group);
    const lane = by.get(group.id);
    if (lane) lane.tasks.push(task); else by.set(group.id, { group, tasks: [task] });
  }
  return [...by.values()].sort((a, b) => compareNames(a.group, b.group)).map(({ group, tasks }) => {
    const id = `${q.group}:${group.id}`;
    const common = { id, total: tasks.length, cards: pageOf(tasks, shown[id], revealId) };
    return q.group === 'agent' ? { ...common, by: 'agent', agent: group.name } : { ...common, by: 'machine', machine: group };
  });
}
