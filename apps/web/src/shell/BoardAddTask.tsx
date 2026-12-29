import { useContext } from 'react';
import { t } from '../i18n';
import { BoardEditContext } from '../components/boardContexts';
import { askAddTask } from '../components/boardQuery';
import { Icon } from '../components/Icon';
import { Button } from '../components/kit';
import { boardKey, type BoardModel } from '../net/view';

/** The second area's head's one primary action (t-4357, the frame's "Add task"): where this window may add to the shown board (a shared
 *  board, a member's or the owner's live window). It opens the board's columns, which open the new task's dialog. `askKey`: on a phone, where
 *  it is a + in the project's head, the key its columns listen on; a machine's own board that takes the owner's edits adds from there too. */
export function BoardAddTask({ board, onTasks, askKey }: { board: BoardModel; onTasks: () => void; askKey?: string }) {
  const editing = useContext(BoardEditContext);
  // Exactly what the columns edit through (BoardBody): a machine's own board only by the machine, never by the hub's edit.
  const api = askKey && board.writer ? editing?.machine?.(board.writer.id) : editing;
  if ((!askKey && board.writer) || (!board.writer && !board.shared) || !api?.edit || board.frozen) return null;
  if (askKey) return <Button variant="primary" size="sm" className="size-11 flex-none p-0!" data-board-add-task="" aria-label={t('board-task-add')} title={t('board-task-add')}
    onClick={(e) => { onTasks(); askAddTask(askKey, e.currentTarget); }}><Icon name="plus" className="size-5" /></Button>;
  return <Button variant="primary" size="sm" data-board-add-task="" onClick={(e) => { onTasks(); askAddTask(boardKey(board), e.currentTarget); }}>
    <Icon name="plus" className="size-4" />{t('board-task-add')}
  </Button>;
}
