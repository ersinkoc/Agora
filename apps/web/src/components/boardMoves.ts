import type { ColumnId } from './boardColumns';

export type BoardMove = 'place' | 'give' | 'take-back' | 'return' | 'accept' | 'stage' | 'reopen';
export type BoardMoveRights = Partial<Record<BoardMove, boolean>>;

// ADR-0163's table: from the column a card shows in, to a column, the one action that move is. A pair not listed is refused: nothing goes
// to Review (only the holder's completion) or to Blocked (only what a task waits on), a waiting task is not given (`task.blocked`), only a
// person's Accept makes a task done, and Doing, Review and Done keep the agents' order.
const moves: Record<ColumnId, Partial<Record<ColumnId, BoardMove>>> = {
  backlog: { backlog: 'place', todo: 'stage', doing: 'give' },
  todo: { todo: 'place', backlog: 'stage', doing: 'give' },
  doing: { backlog: 'take-back', todo: 'take-back' },
  review: { backlog: 'return', todo: 'return', done: 'accept' },
  blocked: { backlog: 'stage', todo: 'stage' },
  done: { backlog: 'reopen', todo: 'reopen' },
};

/** A move is offered only when the board and the window can already perform its action. `stage` is the column a person put the task in
 *  (a Blocked task keeps it): changing it to the one it has is no move. A move that ends in To do (take back, return and reopen there) also
 *  sets the stage, so it needs that right too. */
export function dropFor(from: ColumnId, target: ColumnId, rights: BoardMoveRights, stage: 'backlog' | 'todo' = 'backlog'): BoardMove | undefined {
  const move = moves[from][target];
  if (!move || !rights[move]) return undefined;
  if (move === 'stage' && from === 'blocked' && target === stage) return undefined;
  if (target === 'todo' && move !== 'place' && move !== 'give' && !rights.stage) return undefined;
  return move;
}
