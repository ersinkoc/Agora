// ADR-0125 Amendment C (t-6479): the owner's switch of a shared board's Review, answered by the hub (`TaskReviewSet`, no target node).
import type { agora } from '../gen/agora.js';
import type { CommandBody } from './live';

type Command = (node: string, body: CommandBody) => Promise<agora.v1.CommandOk.$Properties>;

/** The hub's word for the switch, offered to the unscoped owner's window only. */
export const REVIEW_SET_CAPABILITY = 'task.review.set.v1';

/** Turns a shared project's Review on or off; rejects with the hub's refusal (`task.review_pending` names a task still waiting). */
export async function setReview(command: Command, projectId: string, enabled: boolean): Promise<void> {
  await command('', { taskReviewSet: { projectId, enabled } });
}
