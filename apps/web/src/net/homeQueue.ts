// Home's queue (ADR-0024 Amendment C, concept A; t-11053 S5c): what needs the person, the reports waiting for their decision, what is
// unread, and the overview, as Home's list shows them and its main area opens on them. Pure: the window passes what it holds.
import { needsAttention, type AgentTileModel } from '../model';
import { attentionList, awayLast, type AttentionItem } from './fleet';
import { chatRooms, chatUnread } from './chatRooms';
import type { PairCard } from './pairing';
import type { ApprovalModel, BoardModel, BoardTaskModel, MessageModel } from './view';
import { HOME_OVERVIEW, homeNeedsItem, homeReviewItem } from './homeItem';

// Home's items (`needs/<key>`, `review/<task>`, `overview`) live in ./homeItem, which the address table reads without this module's imports.
export { HOME_NEEDS_ALL, HOME_OVERVIEW, homeNeedsItem, homeReviewItem, parseHomeItem, type HomeItem } from './homeItem';

/** What needs you, as Home's icon and the status bar count it: every request, and every agent that waits without one (an agent once),
 *  and every flow whose end is told (t-15686). */
export function needsCount(s: { approvals: readonly ApprovalModel[]; fleet: readonly AgentTileModel[]; flowEnds?: number }): number {
  const attention = needsAttention([...s.fleet]);
  return attention.length + s.approvals.filter((x) => !attention.some((a) => a.id === x.agentId)).length + (s.flowEnds ?? 0);
}

/** What needs the person, most urgent first (`attentionList`: requests and machines asking to join by when they run out, then agents
 *  that wait in their terminals). Home's count is `needsCount`, the icon's and the status bar's; this is the list under it. */
export const needsQueue = (approvals: readonly ApprovalModel[], fleet: readonly AgentTileModel[], pairs: readonly PairCard[] = []): AttentionItem[] =>
  attentionList(approvals, fleet, pairs);

/** A report in Review: the task, and the board that holds it (its writer decides where Accept goes). */
export interface ReviewEntry { board: BoardModel; task: BoardTaskModel & { review: NonNullable<BoardTaskModel['review']>; taskId: string } }

const inReview = (task: BoardTaskModel): task is ReviewEntry['task'] => task.status === 'review' && !!task.review && !task.review.reviews && !!task.taskId;

/** Every report waiting in Review, board by board as the window holds them; a task the window holds twice is listed once (the first). */
export function reviewQueue(boards: readonly BoardModel[]): ReviewEntry[] {
  const seen = new Set<string>();
  const out: ReviewEntry[] = [];
  for (const board of boards) {
    for (const task of board.tasks) {
      if (!inReview(task) || seen.has(task.id)) continue;
      seen.add(task.id);
      out.push({ board, task });
    }
  }
  return out;
}

/** A room or a conversation with messages its agents have not read: Team chat's count, by the same rule (`chatUnread`). */
export interface UnreadEntry { key: string; kind: 'room' | 'talk'; count: number; lastMs: number }
export const UNREAD_SHOWN = 5;

/** The rooms and conversations with unread messages, the latest first; Home lists the first `UNREAD_SHOWN` and links Team chat for more. */
export function unreadQueue(fleet: Parameters<typeof chatUnread>[0], messages: readonly MessageModel[]): UnreadEntry[] {
  const unread = chatUnread(fleet, messages);
  if (unread.rooms.size === 0 && unread.talks.size === 0) return [];
  const { rooms, talks } = chatRooms(fleet, messages);
  const out: UnreadEntry[] = [];
  for (const r of rooms) { const count = unread.rooms.get(r.key) ?? 0; if (count > 0) out.push({ key: r.key, kind: 'room', count, lastMs: r.lastMs ?? 0 }); }
  for (const x of talks) { const count = unread.talks.get(x.key) ?? 0; if (count > 0) out.push({ key: x.key, kind: 'talk', count, lastMs: x.lastMs }); }
  return out.sort((a, b) => b.lastMs - a.lastMs || a.key.localeCompare(b.key));
}

/** What Home's main area opens on with nothing chosen: the request (or machine asking to join) that runs out first, else the first
 *  report in Review, else the overview. An agent that waits in its terminal has no detail of its own here: its row opens the agent. */
export function homeDefault(needs: readonly AttentionItem[], reviews: readonly ReviewEntry[]): string {
  const ask = needs.find((x) => x.kind !== 'agent');
  if (ask) return homeNeedsItem(ask.key);
  if (reviews[0]) return homeReviewItem(reviews[0].task.id);
  return HOME_OVERVIEW;
}

/** The agents at work, for Home's Working list: those of an away machine last (their number is `workingCounts`' `away`). An agent that
 *  waits for the person is not one. */
export const workingAgents = <A extends Pick<AgentTileModel, 'state' | 'closed' | 'away'>>(fleet: readonly A[]): A[] => awayLast(fleet.filter((a) => a.state === 'working' && !a.closed));
