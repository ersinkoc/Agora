import { useContext } from 'react';
import { t } from '../i18n';
import { BoardEditContext } from '../components/boardContexts';
import { askAddTask } from '../components/boardQuery';
import { Icon } from '../components/Icon';
import { Button } from '../components/kit';
import { boardKey, type BoardModel } from '../net/view';

/** The second area's head's one primary action (t-4357, the frame's "Add task"): where this window may add to the shown board (a shared
 *  board, a member's or the owner's live window). It opens the board's columns, which open the new task's dialog. */
export function BoardAddTask({ board, onTasks }: { board: BoardModel; onTasks: () => void }) {
  const editing = useContext(BoardEditContext);
  if (board.writer || !board.shared || !editing?.edit) return null;
  return <Button variant="primary" size="sm" data-board-add-task="" onClick={(e) => { onTasks(); askAddTask(boardKey(board), e.currentTarget); }}>
    <Icon name="plus" className="size-4" />{t('board-task-add')}
  </Button>;
}
