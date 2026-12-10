import { agora } from '../gen/agora.js';
import type { Live } from './live';
import { refusalKey } from './refusal';
import { TASK_TRANSFER_CAPABILITY, TASK_TRANSFER_SHARED_CAPABILITY, type TransferRequest, type TransferResult } from './taskTransfer';

export const BOARD_EDIT_CAPABILITY = 'board.edit.v1';
export const BOARD_HISTORY_CAPABILITY = 'board.history.v1';
/** ADR-0163: the hub keeps To do (`TaskFields.stage`), says which tasks wait (`waits`), and reopens a done task. */
export const BOARD_STAGE_CAPABILITY = 'board.stage.v1';
export const PRIORITIES = [
  agora.v1.TaskPriority.TASK_PRIORITY_UNSPECIFIED,
  agora.v1.TaskPriority.TASK_PRIORITY_LOW,
  agora.v1.TaskPriority.TASK_PRIORITY_NORMAL,
  agora.v1.TaskPriority.TASK_PRIORITY_HIGH,
  agora.v1.TaskPriority.TASK_PRIORITY_URGENT,
] as const;

export const priorityKey = (priority: number) => `board-priority-${PRIORITIES.includes(priority) ? priority : 0}`;

export type ClaimRevision = NonNullable<agora.v1.TaskReadResult.$Properties['claimRevision']>;
type Edit = Omit<agora.v1.BoardEdit.$Properties, 'projectId' | 'edit'>;

export interface BoardEditApi {
  byId?: boolean;
  read?: (projectId: string, taskId: string) => Promise<agora.v1.TaskReadResult.$Properties>;
  edit?: (projectId: string, edit: Edit) => Promise<void>;
  takeBack?: (projectId: string, taskId: string, claimRevision: ClaimRevision) => Promise<void>;
  /** ADR-0156 slice 3 (t-3205 S9): hand a held task on at its holder's checkpoint; the owner of the whole hub only. */
  transfer?: (request: TransferRequest) => Promise<TransferResult>;
  /** The hub also takes a hand-on of a task on the shared board (`task.transfer.shared.v1`, S8b); only beside `transfer`. */
  transferShared?: boolean;
  /** ADR-0163: the hub keeps To do and reopens a done task (`board.stage.v1`); every window shows To do, the owner's moves cards there. */
  stage?: boolean;
}

export function boardEditApi(command: Live['command'], caps: readonly string[], role: 'owner' | 'member'): BoardEditApi {
  const history = caps.includes(BOARD_HISTORY_CAPABILITY);
  const owner = role === 'owner';
  return {
    ...(!owner && history ? { byId: true } : {}),
    ...(caps.includes(BOARD_STAGE_CAPABILITY) ? { stage: true } : {}),
    ...(history ? {
      read: async (projectId, taskId) => {
        const { taskRead } = await command('', { taskRead: { projectId, taskId } });
        if (!taskRead) throw new Error();
        return taskRead;
      },
    } : {}),
    ...(owner && caps.includes(BOARD_EDIT_CAPABILITY) ? {
      edit: async (projectId, edit) => { await command('', { boardEdit: { ...edit, projectId } }); },
    } : {}),
    ...(owner && history ? {
      takeBack: async (projectId, taskId, claimRevision) => { await command('', { taskTakeBack: { projectId, taskId, claimRevision } }); },
    } : {}),
    ...(owner && caps.includes(TASK_TRANSFER_CAPABILITY) ? {
      transfer: async (request) => {
        const { taskTransfer } = await command('', { taskTransfer: request });
        if (!taskTransfer) throw new Error();
        return taskTransfer;
      },
      ...(caps.includes(TASK_TRANSFER_SHARED_CAPABILITY) ? { transferShared: true } : {}),
    } : {}),
  };
}

export function boardEditError(error: unknown): string {
  const { code, params } = (error ?? {}) as { code?: string; params?: Record<string, string> };
  if (code === 'protocol.invalid_message' && params?.field === 'claim_revision') return 'board-task-claim-changed';
  if (code === 'board.full') return 'board-task-board-full';
  if (code === 'auth.forbidden') return 'board-task-forbidden';
  return (code && refusalKey(code)) || 'board-task-request-failed';
}
