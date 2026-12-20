// t-10886: the command palette finds a task by its number ("t-6641", "T-6641", "6641", "#6641"). Only a query that is a number brings
// tasks up, so the palette does not rank every card of every board on each key; it reads the board each project's Board shows
// (`projectBoard`), and a card the board has not recorded yet (`local:`) has no number to find.
import { boardKey, projectBoard, type BoardModel, type BoardTaskModel } from './view';
import { sameProject } from '../terminal/typingGrant';
import { taskNumberOf } from '../components/TaskNumber';
import { askOpenTask } from '../components/boardQuery';
import type { TaskRefLookup } from '../components/TaskRef';
import { requestPlace } from '../layout/requests';

// Up to 20 digits: a machine's own board numbers its tasks by time (`t-1797656984306001`, 16 digits); a shared board counts up from 1.
const NUMBER_QUERY = /^#?(?:t-?)?(\d{1,20})$/i;

/** The digits a query names a task by, or undefined when it is not a task number. */
export function taskNumberQuery(query: string): string | undefined {
  return NUMBER_QUERY.exec(query.trim())?.[1];
}

export interface FoundTask {
  board: BoardModel;
  task: BoardTaskModel;
  number: string;
  /** The project's name, when another project's board has a task with the same number (machine boards keep numbers of their own). */
  project?: string;
}

/** The tasks the query names: the one with exactly that number first, then those whose number starts with it, lowest first, at most
 *  `limit`. */
export function tasksByNumber(boards: readonly BoardModel[], query: string, limit = 8): FoundTask[] {
  const digits = taskNumberQuery(query);
  if (!digits) return [];
  const found: (FoundTask & { digits: string })[] = [];
  for (const board of boards) {
    if (projectBoard(boards, board.projectId) !== board) continue;
    for (const task of board.tasks) {
      const number = taskNumberOf(task.taskId);
      const own = number && /^t-?(\d+)$/i.exec(number)?.[1];
      if (own && own.startsWith(digits)) found.push({ board, task, number, digits: own });
    }
  }
  const shown = found
    .sort((a, b) => a.digits.length - b.digits.length || (a.digits < b.digits ? -1 : a.digits > b.digits ? 1 : 0))
    .slice(0, limit);
  const twice = new Set(shown.filter((x, i) => shown.findIndex((y) => y.number.toLowerCase() === x.number.toLowerCase()) !== i)
    .map((x) => x.number.toLowerCase()));
  return shown.map(({ board, task, number }) =>
    (twice.has(number.toLowerCase()) ? { board, task, number, project: board.project || board.projectId } : { board, task, number }));
}

/** Opens a found task: Board on its project, and its details over the columns (`askOpenTask`), from the palette or a number in text.
 *  The place is asked for on the Tasks tab itself: the project's page may write its address again as it opens (its own spelling of the
 *  project's id), and a request without the tab then put Overview back over the switch to Tasks, so the details never opened. */
export function openFoundTask({ board, task }: Pick<FoundTask, 'board' | 'task'>): void {
  requestPlace('board', board.projectId, { section: 'columns' });
  askOpenTask(boardKey(board), task.id);
}

/** The window's lookup for numbers in text (`TaskRef.tsx`): exactly one task with that number, in `project` when one is named. */
export function taskRefLookup(boards: readonly BoardModel[]): TaskRefLookup {
  return (number, project) => {
    const want = number.toLowerCase();
    let only: { board: BoardModel; task: BoardTaskModel } | undefined;
    for (const board of boards) {
      if (projectBoard(boards, board.projectId) !== board || (project !== undefined && !sameProject(board.projectId, project))) continue;
      for (const task of board.tasks) {
        if (taskNumberOf(task.taskId)?.toLowerCase() !== want) continue;
        if (only) return undefined;
        only = { board, task };
      }
    }
    const found = only;
    return found && { title: found.task.title, open: () => openFoundTask(found) };
  };
}
