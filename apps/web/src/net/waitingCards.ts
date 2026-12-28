import { columnOf, STAGE_TODO } from '../components/boardColumns';
import { taskNumberOf } from '../components/TaskNumber';
import { sameProject } from '../terminal/typingGrant';
import type { AgentTileModel } from '../model';
import type { BoardModel, BoardTaskModel } from './view';

const todo = (task: BoardTaskModel) => Number(task.fields?.stage === STAGE_TODO);
const nextFirst = (a: BoardTaskModel, b: BoardTaskModel) => todo(b) - todo(a) || (b.fields?.priority ?? 0) - (a.fields?.priority ?? 0);

/** The cards an agent of a project can start from (t-15999, t-16001): open, held by nobody and waiting on nothing. The ones the person marked
 *  To do come first, then by priority, then in the board's own order. A frozen board has none: nothing on it can be taken. */
export function waitingCards(board: BoardModel | undefined): BoardTaskModel[] {
  if (!board || board.frozen) return [];
  return board.tasks.filter((task) => task.status === 'open' && !task.ownerHidden && !task.ownerId && columnOf(task) === 'backlog')
    .sort(nextFirst);
}

/** How many cards an empty conversation offers to start from. */
export const START_CARDS = 4;

/** The cards an agent's empty conversation offers (t-16175): the waiting cards of its own project, from the shared board and from its own
 *  machine's. Only those it can take by their number: not one the board has not recorded yet, nor one a flow is at work on. None for an
 *  agent known to have no board tools. */
export function startCards(boards: readonly BoardModel[] | undefined, agent: Pick<AgentTileModel, 'projectId' | 'machineId' | 'meshReach'>): BoardTaskModel[] {
  const project = agent.projectId;
  if (!boards || !project || agent.meshReach?.reason === 'no_mesh_tool') return [];
  return boards.filter((b) => !!b.projectId && sameProject(b.projectId, project) && (!b.writer || b.writer.id === agent.machineId))
    .flatMap(waitingCards)
    .filter((task) => taskNumberOf(task.taskId) && (!task.flowRun || task.flowRun.state === 'ended'))
    .sort(nextFirst).slice(0, START_CARDS);
}
