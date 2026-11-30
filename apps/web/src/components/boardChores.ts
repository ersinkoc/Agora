import { replaceHidden } from '../net/hidden';
import type { BoardTaskModel } from '../net/view';
import { COLUMN_PAGE, OWNER_MAX, TITLE_MAX, columnsOf, plain, type ColumnId } from './boardColumns';

// ADR-0096 decision 6 (step 3): the board chores the window does itself, with no agent and no model: filter, sort and group the tasks it
// already has. Plain code over the board's data, in this window only: nothing is sent, nothing is stored on the board, and no task changes.
// Pure: no I/O, no state. The board's data has no times and no dependencies, so "newest" is the order the window learnt of the tasks, and
// nothing here can say a task is stale or blocked by another.
export type BoardSort = 'added' | 'newest' | 'title';
export type BoardGroup = 'column' | 'agent';
export interface BoardQuery { text: string; sort: BoardSort; group: BoardGroup }
export const BOARD_SORTS: readonly BoardSort[] = ['added', 'newest', 'title'];
export const BOARD_GROUPS: readonly BoardGroup[] = ['column', 'agent'];
export const ALL_TASKS: BoardQuery = { text: '', sort: 'added', group: 'column' };
// A filter longer than this is cut: it is matched against short, cut task text anyway.
export const FILTER_MAX = 120;

/** The column a task is in, as the board draws it (ADR-0095, with ADR-0125's Review). */
export const STATUS_COLUMN: Record<BoardTaskModel['status'], ColumnId> = { open: 'backlog', claimed: 'doing', review: 'review', done: 'done' };

const fold = (s: string) => s.toLocaleLowerCase().normalize('NFKD').replace(/\p{M}/gu, '');
// The text a filter looks in: hidden characters taken out (a card shows them as marks; one put inside a word must not hide it from the
// filter), cut to a bound as the card cuts it.
const bare = (s: string, max: number) => replaceHidden(s.slice(0, max * 4), '');

/** Whether a task matches the filter: every word of it, in the task's title, its parent task's title or the name of the agent that holds
 *  it, in any case and with or without accents. */
export function matches(task: BoardTaskModel, text: string): boolean {
  const words = fold(text.slice(0, FILTER_MAX)).split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const hay = fold(`${bare(task.title, TITLE_MAX * 2)} ${bare(task.parent?.title ?? '', TITLE_MAX)} ${bare(task.owner, OWNER_MAX)}`);
  return words.every((w) => hay.includes(w));
}

/** The tasks that match, in the order asked for. `added` is the board's own order (as the window learnt of them). */
export function choreTasks(tasks: readonly BoardTaskModel[], q: BoardQuery): BoardTaskModel[] {
  const kept = tasks.filter((task) => matches(task, q.text));
  if (q.sort === 'newest') return kept.reverse();
  if (q.sort === 'title') {
    const title = (task: BoardTaskModel) => plain(task.title, TITLE_MAX);
    return kept.map((task, i) => ({ task, i, key: title(task) }))
      .sort((a, b) => a.key.localeCompare(b.key, undefined, { sensitivity: 'base', numeric: true }) || a.i - b.i).map((x) => x.task);
  }
  return kept;
}

/** One lane of the board: a column (Backlog, Doing, Review when the board has it, Done), or one agent's tasks (`agent` empty: the tasks
 *  nobody holds yet). */
export type Lane = { id: string; total: number; cards: BoardTaskModel[] } & ({ by: 'column'; column: ColumnId } | { by: 'agent'; agent: string });

/** The lanes the board shows for a query, each with at most `COLUMN_PAGE` cards (more on request, by lane id in `shown`). By column: the
 *  board's columns, always (Review only where the board reviews tasks or one is in review). By agent: the tasks nobody holds yet first,
 *  then each agent's (Doing, Review and Done) by name. */
export function lanesOf(tasks: readonly BoardTaskModel[], q: BoardQuery, shown: Readonly<Record<string, number>> = {}, review = false): Lane[] {
  const list = choreTasks(tasks, q);
  if (q.group === 'column') {
    const byColumn: Partial<Record<ColumnId, number>> = {};
    for (const [k, v] of Object.entries(shown)) if (k.startsWith('col:')) byColumn[k.slice(4) as ColumnId] = v;
    return columnsOf(list, byColumn, review || tasks.some((t) => t.status === 'review'))
      .map((c) => ({ id: `col:${c.id}`, by: 'column', column: c.id, total: c.total, cards: c.cards }));
  }
  const by = new Map<string, BoardTaskModel[]>();
  for (const task of list) {
    const who = task.status === 'open' ? '' : plain(task.owner, OWNER_MAX);
    const lane = by.get(who);
    if (lane) lane.push(task); else by.set(who, [task]);
  }
  const names = [...by.keys()].filter(Boolean).sort((a, b) => a.localeCompare(b, undefined, { sensitivity: 'base', numeric: true }));
  return (by.has('') ? ['', ...names] : names).map((agent) => {
    const all = by.get(agent) ?? [];
    const id = `agent:${agent}`;
    return { id, by: 'agent', agent, total: all.length, cards: all.slice(0, Math.max(COLUMN_PAGE, shown[id] ?? 0)) };
  });
}
