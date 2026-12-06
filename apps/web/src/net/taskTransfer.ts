// ADR-0156 slice 3 (t-3205 S9), the window's side of handing a task on at its holder's checkpoint (`TaskTransfer`, capability
// `task.transfer.v1`, which the hub lists for the owner of the whole hub only). Which board takes it is the board's to say: a machine's own
// board from S5, the shared board later. So the window offers **Hand on at checkpoint…** by the card's board, never by the hub's word
// alone, and shows the shared board's action as unavailable (agora-ac N1). Pure: the node and the hub check everything again.
import type { agora } from '../gen/agora.js';
import type { AgentTileModel } from '../model';
import { fromHex } from './devices';
import { refusalKey } from './refusal';

export const TASK_TRANSFER_CAPABILITY = 'task.transfer.v1';

export type Checkpoint = agora.v1.TaskCheckpoint.$Properties;
export type TransferRecord = agora.v1.TaskTransferRecord.$Properties;
export type TransferRequest = agora.v1.TaskTransfer.$Properties;
export type TransferResult = agora.v1.TaskTransferResult.$Properties;

/** Where a card's hand-on stands: offered on a machine's own board, not yet on the shared board, or not at all (no checkpoint, not
 *  held, not the owner). */
export type HandOn = 'offer' | 'shared-not-yet' | 'none';

export function handOnOf(card: { status: string; checkpoint?: Checkpoint }, writer: string | undefined, canTransfer: boolean): HandOn {
  if (!canTransfer || card.status !== 'claimed' || !card.checkpoint) return 'none';
  return writer ? 'offer' : 'shared-not-yet';
}

const isRun = (bytes: Uint8Array | undefined): bytes is Uint8Array => bytes?.length === 16;
const runHexOk = (hex: string | undefined): hex is string => !!hex && /^[0-9a-f]{32}$/i.test(hex);

/** The agents a task on `writer`'s own board can be handed on to: running agents of the task's project on that machine, whose first run
 *  the hub proved (`firstRunId`, the owner's window only), never the holder itself. */
export function handOnTargets(agents: readonly AgentTileModel[], projectId: string, writer: string, holderId: string | undefined): AgentTileModel[] {
  return agents.filter((a) => a.projectId === projectId && a.machineId === writer && a.id !== holderId && !a.closed && !a.interrupted
    && isRun(a.runId) && runHexOk(a.firstRunId));
}

/** 16 random bytes, never all zero: one hand-on's id, kept while its confirmation is open so that a retry repeats the same request. */
export function newTransferId(): Uint8Array {
  const id = new Uint8Array(16);
  do crypto.getRandomValues(id); while (id.every((b) => b === 0));
  return id;
}

/** The `TaskTransfer` for handing `taskId` on to `agent` at `checkpoint`'s claim; `undefined` when the agent cannot be named. */
export function transferRequest(projectId: string, taskId: string, writer: string, checkpoint: Checkpoint, agent: AgentTileModel, id: Uint8Array): TransferRequest | undefined {
  const slash = agent.id.indexOf('/');
  const local = slash >= 0 ? agent.id.slice(slash + 1) : '';
  if (!local || agent.machineId !== writer || !isRun(agent.runId) || !runHexOk(agent.firstRunId)) return undefined;
  return {
    projectId, taskId, transferId: id, claimRevision: checkpoint.claimRevision ?? 0,
    target: { nodeId: writer, agentId: local, firstRunId: fromHex(agent.firstRunId) },
    targetRunId: agent.runId, localBoardNodeId: writer,
  };
}

/** What a refused hand-on says, as a locale key and its arguments. */
export function handOnError(error: unknown): { key: string; args?: Record<string, string> } {
  const { code, params } = (error ?? {}) as { code?: string; params?: Record<string, string> };
  if (code === 'protocol.capability_missing') return { key: 'handon-not-yet' };
  if (code === 'protocol.invalid_message' && params?.field === 'claim_revision') return { key: 'board-task-claim-changed' };
  if (code === 'protocol.invalid_message' && (params?.field === 'target' || params?.field === 'target_run_id')) return { key: 'handon-target-gone' };
  if (code === 'task.checkpoint_missing') return { key: 'handon-no-checkpoint' };
  if (code === 'task.checkpoint_unreachable') return { key: 'handon-unreachable', args: { missing: params?.missing ?? '' } };
  if (code === 'task.leases_held') return { key: 'handon-leases-held', args: { paths: params?.paths ?? '' } };
  if (code === 'task.transfer_reused') return { key: 'handon-reused' };
  if (code === 'auth.forbidden') return { key: 'board-task-forbidden' };
  return { key: (code && refusalKey(code)) || 'board-task-request-failed' };
}

/** A commit as the card shows it: its first 12 characters (the full name is the title). */
export const shortCommit = (commit: string) => commit.slice(0, 12);
