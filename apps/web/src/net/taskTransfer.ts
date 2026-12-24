// ADR-0156 slice 3 (t-3205 S9), the window's side of handing a task on at its holder's checkpoint (`TaskTransfer`, capability
// `task.transfer.v1`, which the hub lists for the owner of the whole hub only). Which board takes it is the board's to say: a machine's own
// board from S5; the shared board once the hub also lists `task.transfer.shared.v1` (S8b, t-3571). So the window offers **Hand on at
// checkpoint…** by the card's board, never by the hub's word alone, and shows the shared board's action as unavailable on a hub without
// it (agora-ac N1). Pure: the node and the hub check everything again.
import type { agora } from '../gen/agora.js';
import type { AgentTileModel } from '../model';
import { fromHex } from './devices';
import { refusalKey } from './refusal';
import { sameProject } from '../terminal/typingGrant';

export const TASK_TRANSFER_CAPABILITY = 'task.transfer.v1';
/** The hub takes a hand-on of a task on the shared board (S8b). */
export const TASK_TRANSFER_SHARED_CAPABILITY = 'task.transfer.shared.v1';
/** What a target's machine must offer for the hub to hand a shared task on to one of its agents (the hub names the first one missing).
 *  `task.transfer.target.v1` (step 2e), not a node board's `task.transfer.v1`, which a machine offers only while it writes a board. */
export const TASK_TRANSFER_TARGET_CAPABILITY = 'task.transfer.target.v1';
export const TRANSFER_TARGET_CAPABILITIES = [TASK_TRANSFER_TARGET_CAPABILITY, 'task.dispatch', 'task.dispatch_ref.v1', 'board.history.v1'] as const;
/** The hub keeps no local agent id longer than this (ADR-0124), and refuses a leader line that names one. */
const MAX_AGENT_ID_BYTES = 256;

/** t-3205 S11b: the leader a hub's TRANSFERRED line names (its `text`, `leader:` and a hub-wide agent key `machine/agent`), read as
 *  strictly as the hub reads it; anything else is the owner's own line. */
export function leaderOfLine(text: string | null | undefined): string | undefined {
  if (!text?.startsWith('leader:')) return undefined;
  const key = text.slice('leader:'.length);
  const slash = key.indexOf('/');
  if (slash <= 0 || slash === key.length - 1) return undefined;
  const agent = key.slice(slash + 1);
  // eslint-disable-next-line no-control-regex
  return agent.includes('/') || new TextEncoder().encode(agent).length > MAX_AGENT_ID_BYTES || /[\u0000-\u001f\u007f-\u009f]/.test(key) ? undefined : key;
}

export type Checkpoint = agora.v1.TaskCheckpoint.$Properties;
export type TransferRecord = agora.v1.TaskTransferRecord.$Properties;
export type TransferRequest = agora.v1.TaskTransfer.$Properties;
export type TransferResult = agora.v1.TaskTransferResult.$Properties;

/** Where a card's hand-on stands: offered (a machine's own board, or the shared board on a hub that takes it), not yet on the shared
 *  board of a hub that does not, or not at all (no checkpoint, not held, not the owner). */
export type HandOn = 'offer' | 'shared-not-yet' | 'none';

export function handOnOf(card: { status: string; checkpoint?: Checkpoint }, writer: string | undefined, canTransfer: boolean, sharedTransfer = false): HandOn {
  if (!canTransfer || card.status !== 'claimed' || !card.checkpoint) return 'none';
  return writer || sharedTransfer ? 'offer' : 'shared-not-yet';
}

const isRun = (bytes: Uint8Array | undefined): bytes is Uint8Array => bytes?.length === 16;
const runHexOk = (hex: string | undefined): hex is string => !!hex && /^[0-9a-f]{32}$/i.test(hex);

/** The agents a task can be handed on to: running agents of the task's project whose first run the hub proved (`firstRunId`, the owner's
 *  window only), never the holder itself; on `writer`'s own board those on that machine, on the shared board (`writer` undefined) those
 *  on a machine in `machines` (connected and offering [`TRANSFER_TARGET_CAPABILITIES`]). */
export function handOnTargets(agents: readonly AgentTileModel[], projectId: string, writer: string | undefined, holderId: string | undefined,
  machines?: ReadonlySet<string>): AgentTileModel[] {
  return agents.filter((a) => a.projectId !== undefined && sameProject(a.projectId, projectId) && a.id !== holderId && !a.closed && !a.interrupted
    && (writer ? a.machineId === writer : !!a.machineId && !!machines?.has(a.machineId))
    && isRun(a.runId) && runHexOk(a.firstRunId));
}

/** 16 random bytes, never all zero: one hand-on's id, kept while its confirmation is open so that a retry repeats the same request. */
export function newTransferId(): Uint8Array {
  const id = new Uint8Array(16);
  do crypto.getRandomValues(id); while (id.every((b) => b === 0));
  return id;
}

/** The `TaskTransfer` for handing `taskId` on to `agent` at `checkpoint`'s claim, on `writer`'s own board or, with `writer` undefined, on
 *  the shared board (`local_board_node_id` empty, the target named on its own machine); `undefined` when the agent cannot be named. */
export function transferRequest(projectId: string, taskId: string, writer: string | undefined, checkpoint: Checkpoint, agent: AgentTileModel, id: Uint8Array): TransferRequest | undefined {
  const slash = agent.id.indexOf('/');
  const local = slash >= 0 ? agent.id.slice(slash + 1) : '';
  const node = agent.machineId;
  if (!local || !node || (writer !== undefined && node !== writer) || !isRun(agent.runId) || !runHexOk(agent.firstRunId)) return undefined;
  return {
    projectId, taskId, transferId: id, claimRevision: checkpoint.claimRevision ?? 0,
    target: { nodeId: node, agentId: local, firstRunId: fromHex(agent.firstRunId) },
    targetRunId: agent.runId, localBoardNodeId: writer ?? '',
  };
}

/** What a refused hand-on says, as a locale key and its arguments. */
export function handOnError(error: unknown): { key: string; args?: Record<string, string> } {
  const { code, params } = (error ?? {}) as { code?: string; params?: Record<string, string> };
  if (code === 'protocol.capability_missing') {
    const capability = params?.capability;
    // The agent's terminal program takes no paste: its machine is as new as it can be, so it says what Give says.
    if (capability === 'terminal.bracketed_paste') return { key: 'give-refused-paste' };
    // The hub names the first of these the target's machine lacks (a machine of 0.3.57 lacks `task.transfer.target.v1`, step 2e): only then
    // does an update help.
    if ((TRANSFER_TARGET_CAPABILITIES as readonly string[]).includes(capability ?? '')) return { key: 'handon-machine-old' };
    // An older hub, or a board that takes no hand-on, names the transfer's own, or nothing.
    if (!capability || capability.startsWith('task.transfer')) return { key: 'handon-not-yet' };
    // Any other: this window cannot say why, so it promises nothing an update would do.
    return { key: 'handon-machine-cannot' };
  }
  // t-13602: the task keeps each hand-on's receipt, durable before its answer, and the confirmation keeps the hand-on's id, so the same
  // request sent again moves the task at most once: each says so, in words true for what happened.
  if (code === 'node.timeout') return { key: 'handon-machine-silent', args: { machine: params?.node_id || 'none' } };
  if (code === 'node.offline') return { key: 'handon-machine-offline', args: { machine: params?.node_id || 'none' } };
  if (code === 'hub.unreachable') return { key: 'handon-link-lost' };
  if (code === 'protocol.invalid_message' && params?.field === 'claim_revision') return { key: 'board-task-claim-changed' };
  if (code === 'protocol.invalid_message' && (params?.field === 'target' || params?.field === 'target_run_id')) return { key: 'handon-target-gone' };
  if (code === 'task.checkpoint_missing') return { key: 'handon-no-checkpoint' };
  // A node before task.checkpoint_unchecked said a look that failed or ran out of time with an empty `missing`: never a sentence with a
  // hole, and not "in time", since it did not say why.
  if (code === 'task.checkpoint_unreachable' && !params?.missing) return { key: 'handon-unchecked', args: { reason: 'failed' } };
  if (code === 'task.checkpoint_unreachable') return { key: 'handon-unreachable', args: { missing: params?.missing ?? '' } };
  if (code === 'task.checkpoint_unchecked') {
    return { key: 'handon-unchecked', args: { reason: params?.reason === 'timeout' ? 'timeout' : 'failed' } };
  }
  if (code === 'task.checkpoint_ref_locked') return { key: 'handon-ref-locked', args: { path: params?.path ?? '' } };
  if (code === 'task.leases_held') return { key: 'handon-leases-held', args: { paths: params?.paths ?? '' } };
  if (code === 'task.transfer_reused') return { key: 'handon-reused' };
  // M1.5 audit (T58): a hand-on is a task given to an agent, so it counts against the same limit as a dispatch, in the same words.
  if (code === 'task.dispatch_limited') return { key: 'give-refused-limited', args: { limit: params?.limit || '8' } };
  if (code === 'auth.forbidden') return { key: 'board-task-forbidden' };
  return { key: (code && refusalKey(code)) || 'board-task-request-failed' };
}

/** A commit as the card shows it: its first 12 characters (the full name is the title). */
export const shortCommit = (commit: string) => commit.slice(0, 12);
