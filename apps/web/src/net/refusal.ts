// What a refused change of an agent says (ADR-0090). A command that did not go through carries a stable code; the window says it in plain
// words from its locale files, and falls back to its general sentence for a code it does not know.

import { mayBeDone, UNCERTAIN } from './errorText';
import { markSkipCapable } from './skipApproval';

/** The machine neither applied nor refused the choice: it waits for the owner's signed approval (ADR-0090 Amendment A, `agent.approval_needed`).
 *  `approvalNeeded` is the hub-wide key `<node>/<approval id>` of the card that is raised for it. */
export interface ApprovalNeeded { approvalNeeded: string }

/** `true`: it went through. `false`: it did not, for a reason not known. A string: the refusal's stable code. An object: it waits for approval. */
export type ActionResult = boolean | string | ApprovalNeeded;

/** What a failed command's error says: `{approvalNeeded}` for `agent.approval_needed` with its id, else the stable code (or `false`). */
export function failure(node: string, e: unknown): ActionResult {
  const err = e as { code?: string; params?: Record<string, string> };
  if (err.code === 'agent.approval_needed') {
    if (!err.params?.approval_id) return false;
    markSkipCapable(node); // only a node that offers `approval.skip_permissions` answers so (see skipApproval.ts)
    return { approvalNeeded: `${node}/${err.params.approval_id}` };
  }
  // The one limit that has its own words: too many requests waiting for this agent (the others read as the machine's general limit).
  if (err.code === 'node.resource_limit' && err.params?.resource === 'skip_approvals_agent') return 'node.resource_limit.skip_approvals_agent';
  // t-18845: a code that often comes after the effect, here certain not to (it never left): a plain no, so only the others read as unknown.
  if (err.code && UNCERTAIN.has(err.code) && !mayBeDone(e)) return false;
  return err.code ? refusalCode(err.code, err.params) : false;
}

// Keep the one flow refusal that tells the person how to take this card, and the card whose last state the board does not know (t-18379:
// a hub opened from an older copy holds it until a person decides it).
export function refusalCode(code: string, params?: Record<string, string>): string {
  if (code === 'flow.not_enabled' && params?.reason === 'giving') return 'flow.not_enabled.giving';
  if ((code === 'task.not_open' || code === 'task.not_owner') && params?.reason === 'behind') return 'task.behind';
  return code;
}

const KEYS: Record<string, string> = {
  'agent.option_unconfirmed': 'refusal-unconfirmed',
  'agent.option_forbidden': 'refusal-forbidden',
  'agent.option_unknown': 'refusal-unknown-option',
  'agent.queue_full': 'prompt-queue-full',
  'protocol.capability_missing': 'refusal-unsupported',
  'node.resource_limit': 'refusal-limit',
  // `node.resource_limit` with resource `skip_approvals_agent` (see `failure`).
  'node.resource_limit.skip_approvals_agent': 'refusal-skip-agent-limit',
  'agent.not_found': 'refusal-agent-gone',
  // ADR-0095: giving a board task to an agent (net/give.ts adds the refusals whose words depend on
  // their parameters or that only giving a task gives, such as `mesh.recipient_unknown`).
  'flow.not_enabled.giving': 'refusal-flow-giving',
  'task.not_open': 'refusal-task-taken',
  // t-18379: `task.not_open` or `task.not_owner` with reason `behind` (see `refusalCode`).
  'task.behind': 'refusal-task-behind',
  'task.blocked': 'refusal-task-blocked',
  // ADR-0163 Amendment A: Mark done on a parent whose subtasks are not all done.
  'task.finish_has_open_subtasks': 'refusal-task-open-subtasks',
  'task.not_found': 'refusal-task-gone',
  'board.unavailable': 'refusal-board-unavailable',
};

/** The locale key to say for a refusal code; undefined for none known (the caller uses its own general sentence). */
export const refusalKey = (code: string): string | undefined => KEYS[code];

/** ADR-0177 (c): `board.full` names the limit it hit (`limit`), and the window says that one and what makes room. A sender that names none
 *  (an older hub or machine), or a limit this window does not know, reads as the general sentence. */
const BOARD_FULL: Record<string, string> = {
  shared_active: 'board-task-board-full-shared-active',
  shared_archive: 'board-task-board-full-shared-archive',
  legacy_join: 'board-task-board-full-legacy-join',
  store_cards: 'board-task-board-full-store-cards',
  store_bytes: 'board-task-board-full-store-bytes',
  team_storage: 'board-task-board-full-team-storage',
  id: 'board-task-board-full-id',
};
export const boardFullKey = (params?: Record<string, string>): string =>
  (params?.limit !== undefined && Object.hasOwn(BOARD_FULL, params.limit) ? BOARD_FULL[params.limit] : undefined) ?? 'board-task-board-full';
export const BOARD_FULL_KEYS: readonly string[] = ['board-task-board-full', ...Object.values(BOARD_FULL)];

/** Every locale key `refusalKey` can return, for tests. */
export const REFUSAL_KEYS: readonly string[] = [...new Set(Object.values(KEYS))];
