import type { BoardTaskModel } from '../net/view';
import type { ColumnId } from './boardColumns';

export type BoardMove = 'place' | 'give' | 'take-back' | 'return' | 'accept';
export type BoardMoveRights = Partial<Record<BoardMove, boolean>>;

const moves: Record<BoardTaskModel['status'], Partial<Record<ColumnId, BoardMove>>> = {
  open: { backlog: 'place', doing: 'give' },
  claimed: { backlog: 'take-back' },
  review: { backlog: 'return', done: 'accept' },
  done: {},
};

/** A move is offered only when the board and the window can already perform its action. */
export function dropFor(status: BoardTaskModel['status'], target: ColumnId, rights: BoardMoveRights): BoardMove | undefined {
  const move = moves[status][target];
  return move && rights[move] ? move : undefined;
}
