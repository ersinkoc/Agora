import { agora } from '../gen/agora.js';
import type { Device } from './approval';
import { signedBoardFinish } from './boardFinish';
import type { Live } from './live';
import { boardFullKey, refusalCode, refusalKey } from './refusal';
import { answerLost } from './requestKey';
import { t } from '../i18n';
import { refusalOf, refusalSentence, UNCERTAIN, type Outcome, type Refusal } from './errorText';
import { TASK_TRANSFER_CAPABILITY, TASK_TRANSFER_SHARED_CAPABILITY, type TransferRequest, type TransferResult } from './taskTransfer';

export const BOARD_EDIT_CAPABILITY = 'board.edit.v1';
export const BOARD_HISTORY_CAPABILITY = 'board.history.v1';
/** ADR-0163: the hub keeps To do (`TaskFields.stage`), says which tasks wait (`waits`), and reopens a done task. */
export const BOARD_STAGE_CAPABILITY = 'board.stage.v1';
/** ADR-0195: the board counts a dependency in Review as met for starting a task, not for finishing it. */
export const BOARD_REVIEW_DEPS_CAPABILITY = 'board.review_deps.v1';
/** ADR-0125 Amendment E: the board's writer keeps the person's words with a Return and gives them to the next agent. */
export const BOARD_REVIEW_NOTE_CAPABILITY = 'board.review_note.v1';
/** The most UTF-8 bytes of those words. */
export const RETURN_NOTE_MAX_BYTES = 1024;
/** ADR-0163 (t-6381, #1279): a machine reads a card on its own board for a window (`TaskRead` sent to it), so the card opens its details. */
export const TASK_READ_LOCAL_CAPABILITY = 'task.read.local.v1';
/** ADR-0163 Amendment A: the hub takes the owner's own Mark done and Send to review (`BoardTaskFinish`). */
export const BOARD_FINISH_CAPABILITY = 'board.finish.v1';
/** ADR-0163 Amendment B: a machine takes a finish on its own board only signed by the owner's device; a hub that publishes this passes
 *  the signature on (an older one drops it, so the machine refuses every finish until the hub is updated). */
export const BOARD_FINISH_SIGNED_CAPABILITY = 'board.finish.signed.v1';
export type FinishTarget = 'done' | 'review';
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
  /** F518994: the link is away: the last live api with every write refused unsent; only an open dialog reads it (BoardEditAwayContext). */
  away?: true;
  byId?: boolean;
  read?: (projectId: string, taskId: string) => Promise<agora.v1.TaskReadResult.$Properties>;
  /** ADR-0208: a new task goes with a `requestKey`; sent again under it after a lost answer, a board that keeps keys answers the task it
   *  already made. An older one makes another, as it always did. */
  edit?: (projectId: string, edit: Edit, requestKey?: string) => Promise<void>;
  takeBack?: (projectId: string, taskId: string, claimRevision: ClaimRevision) => Promise<void>;
  /** ADR-0156 slice 3 (t-3205 S9): hand a held task on at its holder's checkpoint; the owner of the whole hub only. */
  transfer?: (request: TransferRequest) => Promise<TransferResult>;
  /** The hub also takes a hand-on of a task on the shared board (`task.transfer.shared.v1`, S8b); only beside `transfer`. */
  transferShared?: boolean;
  /** ADR-0195: the hub refuses a task's Accept until each task it depends on is done (`board.review_deps.v1`). */
  reviewDeps?: boolean;
  /** ADR-0163: the hub keeps To do and reopens a done task (`board.stage.v1`); every window shows To do, the owner's moves cards there. */
  stage?: boolean;
  /** ADR-0163 Amendment A: the owner's Mark done or Send to review, naming the claim revision read (0 for a task no agent holds) and an
   *  optional reason. */
  finish?: (projectId: string, taskId: string, target: FinishTarget, claimRevision: ClaimRevision, reason: string) => Promise<void>;
  /** ADR-0163 (t-6186, t-6381): what the window does with a card on machine `nodeId`'s own board, sent to that machine: the owner's
   *  edits where it offers `board.stage.v1`, and reading a card's details where it offers `task.read.local.v1`
   *  ([`machineBoardEditApi`]); `undefined` for a machine that offers neither. */
  machine?: (nodeId: string) => BoardEditApi | undefined;
}

/** ADR-0163 Amendment B: what signs a finish sent to a machine's own board, and whether the hub passes the signature on. */
export interface FinishSigner {
  device: Device;
  hubSigned: boolean;
}

function editCaller(command: Live['command'], nodeId: string): NonNullable<BoardEditApi['edit']> {
  return async (projectId, edit, requestKey) => {
    const body = { boardEdit: { ...edit, projectId } };
    await (requestKey ? command(nodeId, body, requestKey) : command(nodeId, body));
  };
}

function finishCaller(command: Live['command'], nodeId: string, signer?: FinishSigner): NonNullable<BoardEditApi['finish']> {
  return async (projectId, taskId, target, claimRevision, reason) => {
    if (!nodeId || !signer) {
      const finishTarget = target === 'review' ? agora.v1.TaskFinishTarget.TASK_FINISH_TARGET_REVIEW : agora.v1.TaskFinishTarget.TASK_FINISH_TARGET_DONE;
      await command(nodeId, { boardEdit: { projectId, finish: { taskId, target: finishTarget, claimRevision, reason } } });
      return;
    }
    const finish = await signedBoardFinish(signer.device, nodeId, projectId, taskId, target, claimRevision, reason);
    try {
      await command(nodeId, { boardEdit: { projectId, finish } });
    } catch (error) {
      // An older hub drops the signature on its way, so the machine refuses it: say the hub must be updated.
      const { code } = (error ?? {}) as { code?: string };
      if (code === 'approval.signature_invalid' && !signer.hubSigned) throw { ...(error as object), code, params: { hub: 'old' } };
      throw error;
    }
  };
}

/**
 * ADR-0163 (t-6186, t-6360): the owner's edits of a card on a machine's own board, for the machines in `stageNodes` (those offering
 * `board.stage.v1`: a new card in a stage, a change, its place among the open cards and a reopen) and `finishNodes` (those offering
 * `board.finish.v1`: Mark done and Send to review), each sent to that machine; the window passes both for its owner only. Nothing
 * else: no Archive (a machine's board keeps none) and no history there yet. t-6381 (#1279): and reading a card's details, for the
 * machines in `readNodes` (those offering `task.read.local.v1`), sent to that machine; the hub lets the owner read, and a member whose
 * grant holds the project there. ADR-0163 Amendment B: a finish there is signed by this window's device (`signer`); without one the
 * window offers no finish on a machine's board.
 */
export function machineBoardEditApi(
  command: Live['command'],
  stageNodes: ReadonlySet<string>,
  finishNodes: ReadonlySet<string> = new Set(),
  readNodes: ReadonlySet<string> = new Set(),
  signer?: FinishSigner,
  reviewDepsNodes: ReadonlySet<string> = new Set(),
): (nodeId: string) => BoardEditApi | undefined {
  const apis = new Map<string, BoardEditApi>();
  return (nodeId) => {
    const canStage = stageNodes.has(nodeId);
    const canFinish = finishNodes.has(nodeId) && !!signer;
    const canRead = readNodes.has(nodeId);
    if (!canStage && !canFinish && !canRead) return undefined;
    let api = apis.get(nodeId);
    if (!api) {
      api = {
        // ADR-0195 (t-12065): the machine keeps the hub's review-dependency rule on its own board (`board.review_deps.v1`).
        ...(reviewDepsNodes.has(nodeId) ? { reviewDeps: true } : {}),
        ...(canStage ? { stage: true, edit: editCaller(command, nodeId) } : {}),
        ...(canFinish ? { finish: finishCaller(command, nodeId, signer) } : {}),
        ...(canRead ? {
          read: async (projectId: string, taskId: string) => {
            const { taskRead } = await command(nodeId, { taskRead: { projectId, taskId } });
            if (!taskRead) throw new Error();
            return taskRead;
          },
        } : {}),
      };
      apis.set(nodeId, api);
    }
    return api;
  };
}

/** ADR-0195: whether a report in Review waits for another to be accepted first: its keeper says so (`waitsOnReview`), or the task
 *  waits (`waits`: a dependency open again) and its keeper keeps the rule, so Accept is refused there (`board.review_deps.v1`). */
export function waitsForReview(fields: { waitsOnReview?: boolean | null; waits?: boolean | null } | undefined, api: { reviewDeps?: boolean } | undefined): boolean {
  return !!fields?.waitsOnReview || (!!fields?.waits && !!api?.reviewDeps);
}

export function boardEditApi(command: Live['command'], caps: readonly string[], role: 'owner' | 'member'): BoardEditApi {
  const history = caps.includes(BOARD_HISTORY_CAPABILITY);
  const owner = role === 'owner';
  return {
    ...(!owner && history ? { byId: true } : {}),
    ...(caps.includes(BOARD_STAGE_CAPABILITY) ? { stage: true } : {}),
    ...(caps.includes(BOARD_REVIEW_DEPS_CAPABILITY) ? { reviewDeps: true } : {}),
    ...(history ? {
      read: async (projectId, taskId) => {
        const { taskRead } = await command('', { taskRead: { projectId, taskId } });
        if (!taskRead) throw new Error();
        return taskRead;
      },
    } : {}),
    ...(owner && caps.includes(BOARD_EDIT_CAPABILITY) ? {
      edit: editCaller(command, ''),
    } : {}),
    ...(owner && caps.includes(BOARD_EDIT_CAPABILITY) && caps.includes(BOARD_FINISH_CAPABILITY) ? {
      finish: finishCaller(command, ''),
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

export const BOARD_OUTCOME: Outcome = { general: 'board-task-request-failed', notDone: 'board-task-not-done', uncertain: 'board-task-uncertain' };
/** Keys that already say it may have been done, or that the link is away (F518994): they stay. */
const BOARD_CAREFUL: ReadonlySet<string> = new Set(['board-task-answer-lost', 'link-offline']);
/** A refused board change as the window keeps it until it is drawn (t-13602): its own key, or the refusal itself when the window has only
 *  its general words for it or the change may have been made after all. */
export type BoardProblem = string | Refusal;
export function boardProblem(error: unknown): BoardProblem {
  const key = boardEditError(error);
  const refusal = refusalOf(error);
  return refusal && !BOARD_CAREFUL.has(key) && (key === BOARD_OUTCOME.general || UNCERTAIN.has(refusal.code)) ? refusal : key;
}
export const boardText = (p: BoardProblem): string => (typeof p === 'string' ? t(p) : refusalSentence(p, BOARD_OUTCOME));

export function boardEditError(error: unknown): string {
  const { code, params } = (error ?? {}) as { code?: string; params?: Record<string, string> };
  // F518994: sent, and its answer was lost (the link ended, or the machine did not answer the hub): it may be done; nothing resends it.
  if (answerLost((error ?? {}) as { code?: string })) return 'board-task-answer-lost';
  if (code === 'protocol.invalid_message' && params?.field === 'claim_revision') return 'board-task-claim-changed';
  // ADR-0163 Amendment A: the task or its claim changed since the window read it.
  if (code === 'task.finish_stale') return 'board-task-claim-changed';
  if (code === 'board.full') return boardFullKey(params);
  if (code === 'auth.forbidden') return 'board-task-forbidden';
  if (code === 'link.away') return 'link-offline';
  // ADR-0163 Amendment B: the machine did not take this window's signature on a finish; an older hub drops it on the way.
  if (code === 'approval.signature_invalid') return params?.hub === 'old' ? 'board-task-finish-hub-old' : 'board-task-finish-signature';
  return (code && refusalKey(refusalCode(code, params))) || 'board-task-request-failed';
}

/** F518994: `api` while the window's link is away: the same slots, so an open editor stays as it was, and every request refused unsent
 *  with the window's offline words (`link-offline`). */
export function awayBoardEdit(api: BoardEditApi): BoardEditApi {
  const refused = () => Promise.reject({ code: 'link.away' });
  const away: BoardEditApi = { ...api, away: true };
  for (const key of ['read', 'edit', 'takeBack', 'transfer', 'finish'] as const) if (api[key]) (away as Record<string, unknown>)[key] = refused;
  if (api.machine) away.machine = (nodeId: string) => { const m = api.machine?.(nodeId); return m ? awayBoardEdit(m) : undefined; };
  return away;
}
