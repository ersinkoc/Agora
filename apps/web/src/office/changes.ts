import type { AgentTileModel, UiState } from '../model';
import type { ApprovalModel, BoardModel, BoardTaskModel } from '../net/view';

// "Just now" (t-2535): the map says what changed from the rows the window already has. A state carries the time it began (`since`),
// a claimed task the time it was taken (`claimAt`/`pickedUp`), and a pending request the time this window first saw it. Nothing new
// crosses the protocol: the Office diffs the view it holds and keeps a short, newest-first feed.
export type OfficeChangeKind = 'state' | 'task' | 'approval';

export interface OfficeChange {
  key: string;
  kind: OfficeChangeKind;
  atMs: number;
  agentId?: string;
  state?: UiState;
  taskId?: string;
  title?: string;
  status?: BoardTaskModel['status'];
  action?: string;
}

interface AgentEntry { state: UiState; since?: number }
interface TaskEntry { status: BoardTaskModel['status']; title: string; ownerId?: string; atMs?: number }
interface ApprovalEntry { agentId: string; action: string }

export interface OfficeSnapshot {
  agents: Map<string, AgentEntry>;
  tasks: Map<string, TaskEntry>;
  approvals: Map<string, ApprovalEntry>;
}

export const CHANGE_WINDOW_MS = 15 * 60_000;
export const CHANGE_FEED_LIMIT = 12;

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
  const pending = new Map(approvals.map((approval) => [approval.id, { agentId: approval.agentId, action: approval.action }] as const));
  return { agents, tasks, approvals: pending };
}

const newest = (changes: readonly OfficeChange[], limit: number): OfficeChange[] =>
  [...changes].sort((a, b) => b.atMs - a.atMs).slice(0, Math.max(0, limit));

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
    out.push({ key: `approval:${id}`, kind: 'approval', atMs: now, agentId: approval.agentId, action: approval.action });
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
      out.push({ key: `approval:${id}`, kind: 'approval', atMs, agentId: approval.agentId, action: approval.action });
    }
  }
  return out;
}

/** Keep one entry per change, newest first, bounded. */
export function mergeChanges(feed: readonly OfficeChange[], fresh: readonly OfficeChange[], limit = CHANGE_FEED_LIMIT): OfficeChange[] {
  const byKey = new Map(feed.map((change) => [change.key, change]));
  for (const change of fresh) byKey.set(change.key, change);
  return newest([...byKey.values()], limit);
}
