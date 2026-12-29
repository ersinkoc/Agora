// The Board's filter when the window's second area holds it (t-4304, the frame's notes-199 "Board": Show, in the second area): the side's
// Show rows and the main area's columns read and change one query. It is for the board shown now: another board starts with every task
// (as `BoardColumns` does with a query of its own), and it lasts for this visit only.
import { useSyncExternalStore } from 'react';
import { ALL_TASKS, type BoardQuery } from './boardChores';

/** The query a phone's board of a project keeps, and the key its + asks on (t-16326). */
export const phoneBoardKey = (board: { projectId: string }) => `phone:${board.projectId}`;

let held: { key: string; query: BoardQuery } | undefined;
const listeners = new Set<() => void>();
const subscribe = (cb: () => void) => { listeners.add(cb); return () => listeners.delete(cb); };

export function setSharedBoardQuery(key: string, query: BoardQuery): void {
  held = { key, query };
  for (const l of listeners) l();
}

/** The shared query for the board `key`, and how to change it; `undefined` without a key (the board keeps a query of its own). */
export function useSharedBoardQuery(key: string | undefined): { query: BoardQuery; set: (q: BoardQuery) => void } | undefined {
  const query = useSyncExternalStore(subscribe, () => (key !== undefined && held?.key === key ? held.query : ALL_TASKS), () => ALL_TASKS);
  return key === undefined ? undefined : { query, set: (q) => setSharedBoardQuery(key, q) };
}

/** t-4357: Add task in the second area's head asks the shown board's columns for their dialog (they may not be drawn yet: Team or
 *  Workspaces is open); the columns take the ask once they are, and focus goes back to `trigger` when the dialog closes. */
let asked: { key: string; trigger: HTMLElement } | undefined;
export function askAddTask(key: string, trigger: HTMLElement): void {
  asked = { key, trigger };
  for (const l of listeners) l();
}
export function takeAddTask(): void {
  asked = undefined;
  for (const l of listeners) l();
}
export function useAddTaskAsk(key: string | undefined): { trigger: HTMLElement } | undefined {
  return useSyncExternalStore(subscribe, () => (key !== undefined && asked?.key === key ? asked : undefined), () => undefined);
}

/** t-10886: the command palette opens a task by its number: the shown board's columns open that task's details once they are drawn (the
 *  palette asks before the Board place is there), and the ask is taken once. */
let openAsked: { key: string; task: string } | undefined;
export function askOpenTask(key: string, task: string): void {
  openAsked = { key, task };
  for (const l of listeners) l();
}
export function takeOpenTask(): void {
  openAsked = undefined;
  for (const l of listeners) l();
}
/** The ask whichever board it is for (the Board place lets go of one for a board it cannot show). */
export function usePendingOpenTask(): { key: string; task: string } | undefined {
  return useSyncExternalStore(subscribe, () => openAsked, () => undefined);
}
export function useOpenTaskAsk(key: string | undefined): { task: string } | undefined {
  return useSyncExternalStore(subscribe, () => (key !== undefined && openAsked?.key === key ? openAsked : undefined), () => undefined);
}

/** F518909: a new session keeps no query (a search text), ask or task of the session before. */
export function forgetBoardAsks(): void {
  held = undefined;
  asked = undefined;
  openAsked = undefined;
  for (const l of listeners) l();
}
