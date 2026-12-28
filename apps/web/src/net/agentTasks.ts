// t-15999: the board's cards one agent has to do with, for the Tasks view of its pane. Read from the boards the window already holds: the
// holder of a card, its review and the handoffs on their way; nothing is asked of a machine.
import type { AgentTileModel } from '../model';
import type { BoardModel, BoardTaskModel } from './view';
import { taskNumberOf } from '../components/TaskNumber';

export interface AgentTask { board: BoardModel; task: BoardTaskModel }
/** Given to the agent and not begun. `given`: it holds the card, but took no turn since; `handed`: another agent handed it over and this one
 *  has not taken it. A card given during a turn is not told apart from the one that turn is about: it counts as in hand. */
export interface NextTask extends AgentTask { why: 'given' | 'handed' }
/** Whether a card in Review waits for this window's person (components/taskDecides.ts). */
export type Decides = (entry: AgentTask) => boolean;
export interface AgentTasks {
  now: AgentTask[];
  next: NextTask[];
  /** In Review and waiting for this person: this window may decide, and no flow judges the card. */
  review: AgentTask[];
  /** In Review, for others to decide: a flow, or somebody with the right. */
  judged: AgentTask[];
  done: AgentTask[];
  /** How many are not finished: the count on the view's button. */
  open: number;
}

/** The card's time is its board's clock, the agent's state its machine's: closer than this says nothing. */
const SKEW_MS = 5_000;

const number = (task: BoardTaskModel) => Number(/\d+$/.exec(taskNumberOf(task.taskId) ?? '')?.[0] ?? 0);

type Entries = Map<string, AgentTask[]>;
interface Index { held: Entries; review: Entries; done: Entries; handed: Entries }
const add = (to: Entries, id: string, entry: AgentTask) => { const list = to.get(id); if (list) list.push(entry); else to.set(id, [entry]); };

/** Every agent's cards, read once from the boards as they are now: many panes ask on each drawing, and a board may hold thousands. */
const indexes = new WeakMap<readonly BoardModel[], Index>();
function indexOf(boards: readonly BoardModel[]): Index {
  const known = indexes.get(boards);
  if (known) return known;
  const index: Index = { held: new Map(), review: new Map(), done: new Map(), handed: new Map() };
  for (const board of boards) for (const task of board.tasks) {
    const entry = { board, task };
    // A machine's own board may name its agent without the machine.
    const holders = task.ownerId ? [task.ownerId, ...(board.writer ? [`${board.writer.id}/${task.ownerId}`] : [])] : [];
    const to = task.status === 'claimed' ? index.held : task.status === 'review' ? index.review : task.status === 'done' ? index.done : undefined;
    if (to) for (const id of holders) add(to, id, entry);
    if (!task.handoffs?.length || (task.status !== 'open' && task.status !== 'claimed')) continue;
    for (const id of new Set(task.handoffs.filter((h) => !h.acknowledged && h.state !== 'failed').map((h) => h.receiverId)))
      if (id && !(task.status === 'claimed' && holders.includes(id))) add(index.handed, id, entry);
  }
  indexes.set(boards, index);
  return index;
}

/** The count on the view's button: how many are open, and whether one of them waits for this person's decision (`decides`). */
export function openTasks(boards: readonly BoardModel[] | undefined, agent: string, decides: Decides): { count: number; needs: boolean } {
  if (!boards) return { count: 0, needs: false };
  const index = indexOf(boards);
  const review = index.review.get(agent) ?? [];
  return { count: (index.held.get(agent)?.length ?? 0) + (index.handed.get(agent)?.length ?? 0) + review.length, needs: review.some(decides) };
}

export function agentTasks(boards: readonly BoardModel[] | undefined, agent: Pick<AgentTileModel, 'id' | 'state' | 'since'>, decides: Decides): AgentTasks {
  const index = boards && indexOf(boards);
  const of = (from: Entries | undefined) => [...(from?.get(agent.id) ?? [])];
  const held = of(index?.held), all = of(index?.review), done = of(index?.done);
  const next = of(index?.handed).map((e): NextTask => ({ ...e, why: 'handed' }));
  // Oldest first: what it took first is what it is on. A card without the time it was taken counts as in hand.
  held.sort((a, b) => (a.task.claimAt ?? 0) - (b.task.claimAt ?? 0) || number(a.task) - number(b.task));
  const idleSince = agent.state === 'working' ? undefined : agent.since;
  const unread = (e: AgentTask) => idleSince !== undefined && e.task.claimAt !== undefined && e.task.claimAt > idleSince + SKEW_MS;
  const now = held.filter((e) => !unread(e));
  const waiting = held.filter(unread).map((e): NextTask => ({ ...e, why: 'given' }));
  done.sort((a, b) => (b.task.review?.decidedAtMs ?? 0) - (a.task.review?.decidedAtMs ?? 0)
    || (b.task.historyPos ?? 0) - (a.task.historyPos ?? 0) || number(b.task) - number(a.task));
  return { now, next: [...waiting, ...next], review: all.filter(decides), judged: all.filter((e) => !decides(e)), done, open: held.length + next.length + all.length };
}
