import type { BoardTaskModel } from '../net/view';
import { visible as showHidden } from '../net/hidden';
import { visibleText } from '../net/untrustedText';

// ADR-0095 step 1, ADR-0163: the columns of a project's board. Backlog = open, To do = open and put there by a person (the stage, where the
// hub keeps it: `board.stage.v1`), Doing = claimed, Review = done by an agent and waiting for a person, Blocked = open and waiting on
// a task that is not done (the same rule `task_claim` keeps; a view, so its stage is kept), Done = done. Pure: no I/O, no state.
export type ColumnId = 'backlog' | 'todo' | 'doing' | 'review' | 'blocked' | 'done';
export const STATUS_COLUMN: Record<BoardTaskModel['status'], ColumnId> = { open: 'backlog', claimed: 'doing', review: 'review', done: 'done' };
/** `TaskStage.TASK_STAGE_TODO`. */
export const STAGE_TODO = 1;

/** Where a task shows: an open task that waits is Blocked whatever its stage; with `todo`, one a person put in To do is there. */
export function columnOf(task: Pick<BoardTaskModel, 'status' | 'fields' | 'waitsOnArchived'>, todo = false): ColumnId {
  if (task.status !== 'open') return STATUS_COLUMN[task.status] ?? 'backlog';
  if (task.fields?.waits || task.waitsOnArchived) return 'blocked';
  return todo && task.fields?.stage === STAGE_TODO ? 'todo' : 'backlog';
}

/** The board's columns in order: To do where the hub keeps the stage, Review where it is on or holds a task. Blocked always shows. */
export function columnOrder(todo: boolean, review: boolean): ColumnId[] {
  return ['backlog', ...(todo ? ['todo' as const] : []), 'doing', ...(review ? ['review' as const] : []), 'blocked', 'done'];
}

// A spammed board must not freeze the window: a column draws this many cards, more on request.
export const COLUMN_PAGE = 50; // t-5499: a lane pages its cards 50 at a time (Show more), inside its own scroll
export const TITLE_MAX = 120; // task text is untrusted; a card shows a short cut of it
export const OWNER_MAX = 48;

export interface Column { id: ColumnId; total: number; cards: BoardTaskModel[] }

export function columnsOf(tasks: readonly BoardTaskModel[], shown: Partial<Record<ColumnId, number>> = {}, review = false, revealId?: string, todo = false): Column[] {
  const all: Record<ColumnId, BoardTaskModel[]> = { backlog: [], todo: [], doing: [], review: [], blocked: [], done: [] };
  for (const task of tasks) all[columnOf(task, todo)].push(task);
  return columnOrder(todo, review || all.review.length > 0).map(id => ({ id, total: all[id].length, cards: pageOf(all[id], shown[id], revealId) }));
}

// A linked parent can be focused beyond the current page without mounting all preceding cards.
export function pageOf(tasks: BoardTaskModel[], shown = 0, revealId?: string): BoardTaskModel[] {
  const size = Math.max(COLUMN_PAGE, shown);
  const cards = tasks.slice(0, size);
  const linked = revealId && tasks.find((task, index) => index >= size && task.id === revealId);
  if (linked) cards.push(linked);
  return cards;
}

// Control characters (C0, C1) and bidirectional controls/isolates never reach the screen; the rest is shown as plain text.
// eslint-disable-next-line no-control-regex
const HIDDEN = /[\u0000-\u0008\u000B-\u001F\u007F-\u009F؜‎‏‪-‮⁦-⁩]/g;

// The text without those hidden characters, line breaks kept (a message read in full).
export const visible = (text: string): string => text.replace(HIDDEN, '');

// Plain text, one line, cut to `max` characters (by code point) with an ellipsis.
export function plain(text: string, max: number, shown = showHidden): string {
  const clean = shown(text).replace(/\s+/g, ' ').trim();
  // A long text is cut before it is split into characters. One unit more than two per character keeps more than `max` of them even
  // when every one is a pair (an emoji), so a cut text always ends in the ellipsis; half a pair at the end is past what is kept. A cut inside a
  // joined emoji leaves no joiner behind.
  const chars = Array.from(clean.length > max * 2 ? clean.slice(0, max * 2 + 1) : clean);
  return chars.length > max ? `${chars.slice(0, max - 1).join('').replace(/\u200d$/, '')}…` : chars.join('');
}

/** What a person or an agent wrote (a task's title, a message's line) on one line: [`plain`], an emoji left whole (`visibleText`, F518951). */
export const plainProse = (text: string, max: number): string => plain(text, max, visibleText);
