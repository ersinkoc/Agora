import { columnOf, STAGE_TODO } from '../components/boardColumns';
import type { BoardModel, BoardTaskModel } from './view';

/** The cards an agent of a project can start from (t-15999, t-16001): open, held by nobody and waiting on nothing. The ones the person marked
 *  To do come first, then by priority, then in the board's own order. A frozen board has none: nothing on it can be taken. */
export function waitingCards(board: BoardModel | undefined): BoardTaskModel[] {
  if (!board || board.frozen) return [];
  const todo = (task: BoardTaskModel) => Number(task.fields?.stage === STAGE_TODO);
  return board.tasks.filter((task) => task.status === 'open' && !task.ownerHidden && !task.ownerId && columnOf(task) === 'backlog')
    .sort((a, b) => todo(b) - todo(a) || (b.fields?.priority ?? 0) - (a.fields?.priority ?? 0));
}
