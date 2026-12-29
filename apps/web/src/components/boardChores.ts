import { searchFold } from '../searchFold';
import { replaceHidden } from '../net/hidden';
import { TEAM_ROLES, type TeamRoleName } from '../net/team';
import type { BoardTaskModel } from '../net/view';
import { OWNER_MAX, TITLE_MAX, columnsOf, pageOf, type ColumnId, plainProse } from './boardColumns';

// ADR-0096 decision 6 (step 3): the board chores the window does itself, with no agent and no model: filter, sort and group the tasks it
// already has. Plain code over the board's data, in this window only: nothing is sent, nothing is stored on the board, and no task changes.
// Pure over the board data. "Newest" is the order the window learnt of the tasks.
export type BoardSort = 'added' | 'newest' | 'title';
export type BoardGroup = 'column' | 'agent' | 'machine';
export interface BoardQuery { text: string; sort: BoardSort; group: BoardGroup; agent?: string; machine?: string; priority?: number; label?: string; role?: TeamRoleName }
/** A card as the Board shows it: the task, and the team role of the agent holding it (ADR-0155 point 10), when it has one. */
export type BoardCard = BoardTaskModel & { ownerRole?: TeamRoleName };
/** The cards with each holder's team role from `roles` (agent tile id → role); the same array when no card holder has one. */
export function withRoles(tasks: readonly BoardTaskModel[], roles: ReadonlyMap<string, TeamRoleName>): readonly BoardCard[] {
  if (roles.size === 0) return tasks;
  return tasks.map((task) => {
    const role = task.ownerId ? roles.get(task.ownerId) : undefined;
    return role ? { ...task, ownerRole: role } : task;
  });
}
/** Whether the query filters anything out, so the Board says how many tasks match. */
export const filtering = (q: BoardQuery) => !!(q.text.trim() || q.agent || q.machine || q.label || q.role || q.priority !== undefined);
/** How many filters beside the search text are in force. */
export const chosenFilters = (q: BoardQuery) => [q.agent, q.machine, q.label, q.role, q.priority].filter((v) => v !== undefined && v !== '').length;
/** The query with every filter cleared, its sort and grouping kept. */
export const unfiltered = (q: BoardQuery): BoardQuery => ({ ...q, text: '', agent: undefined, machine: undefined, label: undefined, priority: undefined, role: undefined });
export const BOARD_SORTS: readonly BoardSort[] = ['added', 'newest', 'title'];
export const BOARD_GROUPS: readonly BoardGroup[] = ['column', 'agent', 'machine'];
export const ALL_TASKS: BoardQuery = { text: '', sort: 'added', group: 'column' };
// A filter longer than this is cut: it is matched against short, cut task text anyway.
export const FILTER_MAX = 120;

// The text a filter looks in: hidden characters taken out (a card shows them as marks; one put inside a word must not hide it from the
// filter), cut to a bound as the card cuts it.
const bare = (s: string, max: number) => replaceHidden(s.slice(0, max * 4), '');

/** Whether a task matches the filter: every word of it, in the task's number ("t-6641", t-10886), title, its parent task's title, or the agent or machine name, in any case and with or without accents. */
export function matches(task: BoardTaskModel, text: string): boolean {
  const words = searchFold(text.slice(0, FILTER_MAX)).split(/\s+/).filter(Boolean);
  if (words.length === 0) return true;
  const hay = searchFold(`${bare(task.taskId?.startsWith('local:') ? '' : task.taskId ?? '', 32)} ${(task.fields?.labels ?? []).map(label => bare(label, 32)).join(' ')} ${bare(task.title, TITLE_MAX * 2)} ${bare(task.parent?.title ?? '', TITLE_MAX)} ${bare(task.owner, OWNER_MAX)} ${bare(task.machine?.name ?? '', OWNER_MAX)}`);
  return words.every((w) => hay.includes(w));
}

function matchesMetadata(task: BoardCard, q: BoardQuery): boolean {
  return (q.priority === undefined || (task.fields?.priority ?? 0) === q.priority)
    && (!q.role || task.ownerRole === q.role)
    && (!q.label || (task.fields?.labels ?? []).some(label => searchFold(label) === q.label));
}

/** Explicit rank first, then descending priority. Stable sorting preserves the board's age order on ties. */
export function backlog(tasks: readonly BoardTaskModel[]): BoardTaskModel[] {
  return tasks.filter(task => task.status === 'open')
    .map(task => ({ task, rank: BigInt(task.fields?.rank?.toString() ?? '0') }))
    .sort((a, b) => a.rank === b.rank ? (b.task.fields?.priority ?? 0) - (a.task.fields?.priority ?? 0)
      : a.rank === 0n ? 1 : b.rank === 0n || a.rank < b.rank ? -1 : 1)
    .map(({ task }) => task);
}

export function boardLabels(tasks: readonly BoardTaskModel[]): BoardIdentity[] {
  const values = new Map<string, string>();
  for (const task of tasks) for (const label of task.fields?.labels ?? []) {
    const id = searchFold(label);
    if (!values.has(id)) values.set(id, label);
  }
  return [...values].map(([id, name]) => ({ id, name })).sort(compareNames);
}

/** The tasks that match. The default puts open cards in backlog order and preserves other card positions. */
export function choreTasks(tasks: readonly BoardCard[], q: BoardQuery): BoardCard[] {
  const kept = tasks.filter((task) => matches(task, q.text) && matchesMetadata(task, q)
    && (!q.agent || identity(task, 'agent').id === q.agent)
    && (!q.machine || identity(task, 'machine').id === q.machine));
  if (q.sort === 'newest') return kept.reverse();
  if (q.sort === 'title') {
    const title = (task: BoardTaskModel) => plainProse(task.title, TITLE_MAX);
    return kept.map((task, i) => ({ task, i, key: title(task) }))
      .sort((a, b) => a.key.localeCompare(b.key, undefined, { sensitivity: 'base', numeric: true }) || a.i - b.i).map((x) => x.task);
  }
  if (!kept.some(task => task.status === 'open' && (task.fields?.rank || task.fields?.priority))) return kept;
  const open = backlog(kept);
  let at = 0;
  return kept.map(task => task.status === 'open' ? open[at++]! : task);
}

type GroupedBy = Exclude<BoardGroup, 'column'>;
export interface BoardIdentity { id: string; name: string }

function identity(task: BoardTaskModel, by: GroupedBy): BoardIdentity {
  if (by === 'machine') return task.machine ?? { id: '', name: '' };
  return task.status === 'open' ? { id: '', name: '' } : { id: task.ownerId || task.owner, name: task.owner };
}

const compareNames = (a: BoardIdentity, b: BoardIdentity) =>
  a.name.localeCompare(b.name, undefined, { sensitivity: 'base', numeric: true }) || a.id.localeCompare(b.id);

/** The roles held by agents on the cards the other filters keep, in the team's order; the chosen one always. */
export function roleChoices(tasks: readonly BoardCard[], q: BoardQuery): TeamRoleName[] {
  const held = new Set<TeamRoleName>(q.role ? [q.role] : []);
  for (const task of tasks) {
    if (task.ownerRole && matches(task, q.text) && matchesMetadata(task, { ...q, role: undefined })
      && (!q.agent || identity(task, 'agent').id === q.agent) && (!q.machine || identity(task, 'machine').id === q.machine)) held.add(task.ownerRole);
  }
  return TEAM_ROLES.filter((role) => held.has(role));
}

export function filterChoices(tasks: readonly BoardCard[], q: BoardQuery, by: GroupedBy): BoardIdentity[] {
  const values = new Map<string, BoardIdentity>();
  const other = by === 'agent' ? 'machine' : 'agent';
  for (const task of tasks) {
    const item = identity(task, by);
    if (item.id && (item.id === q[by] || (!q[other] || identity(task, other).id === q[other]) && matches(task, q.text) && matchesMetadata(task, q))) {
      values.set(item.id, item);
    }
  }
  return [...values.values()].sort(compareNames);
}

/** A lane has its own count and page, whether it groups by status, agent or machine. */
export type Lane = { id: string; total: number; cards: BoardCard[] } & (
  { by: 'column'; column: ColumnId } | (
    { by: 'agent'; agent: string } | { by: 'machine'; machine: BoardIdentity }
  ) & { /** Held by an agent this person is not shown (ADR-0049 Amendment B): neither its name nor its machine's. */ unseen?: boolean }
);

export function lanesOf(tasks: readonly BoardCard[], q: BoardQuery, shown: Readonly<Record<string, number>> = {}, review = false, revealId?: string, todo = false): Lane[] {
  const list = choreTasks(tasks, q);
  if (q.group === 'column') {
    const byColumn: Partial<Record<ColumnId, number>> = {};
    for (const [k, v] of Object.entries(shown)) if (k.startsWith('col:')) byColumn[k.slice(4) as ColumnId] = v;
    return columnsOf(list, byColumn, review || tasks.some((t) => t.status === 'review'), revealId, todo)
      .map((c) => ({ id: `col:${c.id}`, by: 'column', column: c.id, total: c.total, cards: c.cards }));
  }
  const by = new Map<string, { group: BoardIdentity; unseen: boolean; tasks: BoardCard[] }>();
  for (const task of list) {
    const group = identity(task, q.group);
    const unseen = !group.id && !!task.ownerHidden;
    const id = unseen ? `${q.group}-unseen` : `${q.group}:${group.id}`;
    const lane = by.get(id);
    if (lane) lane.tasks.push(task); else by.set(id, { group, unseen, tasks: [task] });
  }
  return [...by].sort(([, a], [, b]) => compareNames(a.group, b.group) || Number(a.unseen) - Number(b.unseen)).map(([id, { group, unseen, tasks }]) => {
    const common = { id, total: tasks.length, cards: pageOf(tasks, shown[id], revealId), ...(unseen ? { unseen } : {}) };
    return q.group === 'agent' ? { ...common, by: 'agent', agent: group.name } : { ...common, by: 'machine', machine: group };
  });
}
