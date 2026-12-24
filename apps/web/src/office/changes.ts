import type { AgentTileModel, UiState } from '../model';
import type { ApprovalModel, BoardModel, BoardTaskModel, MessageModel } from '../net/view';

// "Just now" (t-2535): the map says what changed from the rows the window already has. A state carries the time it began (`since`),
// a claimed task the time it was taken (`claimAt`/`pickedUp`), and a pending request the time its agent began to need you (t-2949: a
// request already pending when the window opens is not new, so it never takes the window's opening time). Nothing new crosses the
// protocol: the Office diffs the view it holds and keeps a short, newest-first feed. Campus adds the messages, dated by themselves.
export type OfficeChangeKind = 'state' | 'task' | 'approval' | 'message';

export interface OfficeChange {
  key: string;
  kind: OfficeChangeKind;
  atMs: number;
  /** t-2949: no time is known (a pending request whose agent's state carries none): listed without one, never as "just now". */
  undated?: boolean;
  agentId?: string;
  state?: UiState;
  taskId?: string;
  title?: string;
  status?: BoardTaskModel['status'];
  action?: string;
  earlier?: boolean;
  /** A message: who wrote it, to whom, and its first line (untrusted text, shown through `visible`). */
  from?: string;
  to?: string;
  text?: string;
}

interface AgentEntry { state: UiState; since?: number }
interface TaskEntry { status: BoardTaskModel['status']; title: string; ownerId?: string; atMs?: number }
interface ApprovalEntry { agentId: string; action: string; requestedAtMs?: number }

export interface OfficeSnapshot {
  agents: Map<string, AgentEntry>;
  tasks: Map<string, TaskEntry>;
  approvals: Map<string, ApprovalEntry>;
}

export const CHANGE_WINDOW_MS = 15 * 60_000;
export const CHANGE_FEED_LIMIT = 12;

const approvalKey = (id: string) => `approval:${id}`;

// Leaving the pending list can also mean expiry. Only the exact request, not another by the same agent, is current.
export function withRequestHistory(feed: readonly OfficeChange[], approvals: readonly Pick<ApprovalModel, 'id'>[]): OfficeChange[] {
  const pending = new Set(approvals.map(approval => approvalKey(approval.id)));
  return feed.map(change => change.kind === 'approval' && !pending.has(change.key) ? { ...change, earlier: true } : change);
}

const taskKey = (board: BoardModel, task: BoardTaskModel) => `${board.projectId}/${task.id}`;

export function officeSnapshot(
  fleet: readonly AgentTileModel[], boards: readonly BoardModel[], approvals: readonly ApprovalModel[],
): OfficeSnapshot {
  const agents = new Map(fleet.map((agent) => [agent.id, { state: agent.state, since: agent.since }] as const));
  const tasks = new Map<string, TaskEntry>();
  for (const board of boards) {
    for (const task of board.tasks) {
      tasks.set(taskKey(board, task), {
        status: task.status, title: task.title, ownerId: task.ownerId,
        atMs: task.claimAt ?? task.pickedUp?.atMs,
      });
    }
  }
  const pending = new Map(approvals.map((approval) => [approval.id, {
    agentId: approval.agentId, action: approval.action, ...(approval.requestedAtMs ? { requestedAtMs: approval.requestedAtMs } : {}),
  }] as const));
  return { agents, tasks, approvals: pending };
}

/** t-2949: one row per agent for its state (the newest), and none for a needs-you state its pending request already says. `pending`
 *  is the agents with a request pending now; without it (a feed of one snapshot), approvals in `changes` are taken as pending. */
function fold(changes: readonly OfficeChange[], pending?: ReadonlySet<string>): OfficeChange[] {
  const asking = pending ?? new Set(changes.flatMap((change) => change.kind === 'approval' && change.agentId ? [change.agentId] : []));
  const seen = new Set<string>();
  return [...changes].sort((a, b) => b.atMs - a.atMs).filter((change) => {
    if (change.kind !== 'state' || !change.agentId) return true;
    if (change.state === 'needs-you' && asking.has(change.agentId)) return false;
    if (seen.has(change.agentId)) return false;
    seen.add(change.agentId);
    return true;
  });
}

const newest = (changes: readonly OfficeChange[], limit: number, pending?: ReadonlySet<string>): OfficeChange[] =>
  fold(changes, pending).slice(0, Math.max(0, limit));

/** When a request was asked: its own time when the window knows it, else when its agent began to need you, if the snapshot knows it. */
function askedAt(snapshot: OfficeSnapshot, approval: ApprovalEntry): number | undefined {
  if (approval.requestedAtMs) return approval.requestedAtMs;
  const agent = snapshot.agents.get(approval.agentId);
  return agent?.state === 'needs-you' && agent.since ? agent.since : undefined;
}

/** The first feed a window shows: what it can date from the rows themselves (old states and claims fall outside the window). */
export function seedChanges(snapshot: OfficeSnapshot, now: number, windowMs = CHANGE_WINDOW_MS, limit = CHANGE_FEED_LIMIT): OfficeChange[] {
  const out: OfficeChange[] = [];
  for (const [agentId, agent] of snapshot.agents) {
    if (agent.since && now - agent.since >= 0 && now - agent.since <= windowMs) {
      out.push({ key: `state:${agentId}:${agent.state}:${agent.since}`, kind: 'state', atMs: agent.since, agentId, state: agent.state });
    }
  }
  for (const [taskId, task] of snapshot.tasks) {
    if (task.status === 'claimed' && task.atMs && now - task.atMs >= 0 && now - task.atMs <= windowMs) {
      out.push({ key: `task:${taskId}:${task.status}:${task.atMs}`, kind: 'task', atMs: task.atMs, agentId: task.ownerId,
        taskId, title: task.title, status: task.status });
    }
  }
  for (const [id, approval] of snapshot.approvals) {
    const at = askedAt(snapshot, approval);
    const atMs = at !== undefined && at <= now ? at : 0;
    out.push({ key: approvalKey(id), kind: 'approval', atMs, ...(atMs ? {} : { undated: true }), agentId: approval.agentId, action: approval.action });
  }
  return newest(out, limit);
}

/** What changed between two views: a state that turned, a task that moved, a request that arrived. The time is when the window saw it. */
export function diffChanges(previous: OfficeSnapshot, next: OfficeSnapshot, atMs: number): OfficeChange[] {
  const out: OfficeChange[] = [];
  for (const [agentId, agent] of next.agents) {
    const before = previous.agents.get(agentId);
    if (before && before.state !== agent.state) {
      out.push({ key: `state:${agentId}:${agent.state}:${atMs}`, kind: 'state', atMs, agentId, state: agent.state });
    }
  }
  for (const [taskId, task] of next.tasks) {
    const before = previous.tasks.get(taskId);
    if (before && before.status !== task.status) {
      out.push({ key: `task:${taskId}:${task.status}:${atMs}`, kind: 'task', atMs, agentId: task.ownerId,
        taskId, title: task.title, status: task.status });
    }
  }
  for (const [id, approval] of next.approvals) {
    if (!previous.approvals.has(id)) {
      out.push({ key: approvalKey(id), kind: 'approval', atMs: Math.min(askedAt(next, approval) ?? atMs, atMs), agentId: approval.agentId,
        action: approval.action });
    }
  }
  return out;
}

/** The messages of the last `windowMs` as feed rows, dated by the message itself, so a reload keeps them (Campus, t-2949). */
export function messageChanges(messages: readonly MessageModel[], now: number, windowMs = CHANGE_WINDOW_MS): OfficeChange[] {
  return messages.filter((message) => message.atMs > 0 && now - message.atMs >= 0 && now - message.atMs <= windowMs).map((message) => ({
    key: `message:${message.atMs}:${JSON.stringify([message.fromId ?? message.from, message.toId ?? message.to, message.body])}`,
    kind: 'message' as const, atMs: message.atMs, agentId: message.fromId,
    from: message.from, to: message.to, text: message.body.split('\n', 1)[0] ?? '',
  }));
}

/** Campus's feed: the changes and the recent messages, folded, newest first. */
export function campusChanges(changes: readonly OfficeChange[], messages: readonly MessageModel[], now: number, limit = CHANGE_FEED_LIMIT,
  pending?: ReadonlySet<string>): OfficeChange[] {
  return newest([...changes, ...messageChanges(messages, now)], limit, pending);
}

/** Office round 5: Campus lists who needs you right above "Just now", so the feed leaves out an agent's turn to needs-you and its
 *  requests while that agent is in the list (`needsYou`, its ids); they come back once it leaves the list, as history. */
export function notListed(changes: readonly OfficeChange[], needsYou: ReadonlySet<string>): readonly OfficeChange[] {
  if (needsYou.size === 0) return changes;
  return changes.filter((change) => !(change.agentId && needsYou.has(change.agentId)
    && (change.kind === 'approval' || (change.kind === 'state' && change.state === 'needs-you'))));
}

/** Keep one entry per change, newest first, bounded. */
export function mergeChanges(feed: readonly OfficeChange[], fresh: readonly OfficeChange[], limit = CHANGE_FEED_LIMIT,
  pending?: ReadonlySet<string>): OfficeChange[] {
  const byKey = new Map(feed.map((change) => [change.key, change]));
  for (const change of fresh) byKey.set(change.key, change);
  return newest([...byKey.values()], limit, pending);
}

/** At most `max` characters of `text`, counted in code points (a pair is never split), cut after a word when one ends in the last third,
 *  with "…" when anything was left out (audit round 3: "Just now" cut a message mid-word). */
export function clipText(text: string, max: number): string {
  const chars = [...text];
  if (chars.length <= max) return text;
  const kept = chars.slice(0, Math.max(0, max - 1));
  const head = kept.join('');
  // The bound and the last word are both counted in code points, so a surrogate pair before a space cannot move the word into
  // (or out of) the last third the way a UTF-16 index would.
  let space = -1;
  for (let i = kept.length - 1; i >= 0; i--) if (/\s/.test(kept[i] ?? '')) { space = i; break; }
  const cut = space >= Math.floor((kept.length * 2) / 3) ? kept.slice(0, space).join('') : head;
  return `${cut.trimEnd()}…`;
}
