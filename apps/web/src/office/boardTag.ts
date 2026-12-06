// t-3326 (Office round 4, gap 20): the floor's board tag says its columns in words while it has room ("3 in backlog · 2 in progress"),
// as Gap 15 did for the campus tags; a narrow stage keeps the coloured marks and their counts.
import { taskColumns, type OfficeFloor } from './model';

export type BoardColumn = (typeof taskColumns)[number];

/** Each column the board wall draws, in the board's order, with how many of the floor's tasks are in it. */
export function boardCounts(tasks: OfficeFloor['tasks']): [BoardColumn, number][] {
  return taskColumns.map((status) => [status, tasks.filter((task) => task.status === status).length]);
}

/** The columns the tag's words name: every column with a task, in the board's order; a column at 0 says nothing. */
export function boardWords(counts: readonly (readonly [BoardColumn, number])[]): [BoardColumn, number][] {
  return counts.filter(([, count]) => count > 0).map(([status, count]) => [status, count]);
}
