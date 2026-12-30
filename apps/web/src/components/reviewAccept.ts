// t-10701: the owner chooses several reports in Review and accepts them together. No new message: the window sends the existing decision
// (ADR-0125 `TaskReviewDecide`, or a machine's own board's signed `LocalTaskReviewDecide`, signed right before its own send) once per
// chosen card, one at a time, each at the report revision the card had when it was chosen. A report that changed since then is never
// accepted unread: it is skipped here, or refused by its keeper as `task.review_stale`, and stays chosen.
import type { BoardTaskModel, TaskReviewModel } from '../net/view';

type Revision = NonNullable<TaskReviewModel['reportRevision']>;

/** A card chosen for accepting, with the report revision it had then. */
export interface ReviewChoice {
  /** The card's id on the board. */
  id: string;
  taskId: string;
  title: string;
  owner: string;
  revision: Revision;
}

/** `blocked` (ADR-0195): the task builds on one not accepted yet; tried again once the others of the batch are. `accepted` is the decision
 *  taken, whichever it was: for a batch Return (t-11729) it means returned. */
export type AcceptOutcome = 'accepted' | 'stale' | 'gone' | 'grant' | 'refused' | 'blocked' | 'failed';

export const reportRevisionOf = (review: TaskReviewModel): Revision => review.reportRevision ?? review.revision;

/** A card that may be chosen: an agent's or a person's report that waits for the owner's decision, on a task the board has recorded. */
export function choiceOf(task: BoardTaskModel): ReviewChoice | undefined {
  const review = task.review;
  if (task.status !== 'review' || review?.state !== 'pending' || review.reviews || !task.taskId || task.taskId.startsWith('local:')) return;
  return { id: task.id, taskId: task.taskId, title: task.title, owner: task.owner, revision: reportRevisionOf(review) };
}

/** Where a chosen card stands on the board now: still waiting at the chosen revision, waiting with a newer report, or out of Review. */
export function standing(choice: ReviewChoice, tasks: readonly BoardTaskModel[]): 'pending' | 'stale' | 'gone' {
  const task = tasks.find(item => item.id === choice.id);
  if (!task || task.status !== 'review' || task.review?.state !== 'pending' || task.review.reviews) return 'gone';
  return String(reportRevisionOf(task.review)) === String(choice.revision) ? 'pending' : 'stale';
}

/** What a refused decision means for the person: the stable code, never its text. */
export function outcomeOfError(error: unknown): AcceptOutcome {
  const code = (error as { code?: unknown } | null)?.code;
  if (code === 'task.review_stale') return 'stale';
  if (code === 'task.not_found') return 'gone';
  if (code === 'approval.grant_required') return 'grant';
  if (code === 'auth.forbidden') return 'refused';
  if (code === 'task.blocked') return 'blocked';
  return 'failed';
}

/**
 * Accepts the chosen cards in turn. Before each send the card is looked up on the board as it is now (`tasks()`), so one that left Review
 * or got a newer report is not sent. A machine's grant question (`grant`) stops the run: the rest wait until the person answers it.
 * `stopped()` is read between cards; the one in flight finishes. Each card's outcome is reported as it is known (a card tried again is
 * reported again: its last outcome stands).
 * ADR-0195: a card refused because a task it builds on is not accepted yet (`blocked`) is tried again after the others, pass after pass,
 * while a pass accepts something and at most once per chosen card, so choosing a task and what it builds on accepts both.
 */
export async function acceptInTurn(choices: readonly ReviewChoice[], run: {
  send: (choice: ReviewChoice) => Promise<void>;
  tasks: () => readonly BoardTaskModel[];
  stopped: () => boolean;
  step: (id: string, outcome: AcceptOutcome) => void;
}): Promise<void> {
  let left = choices;
  for (let pass = 0; pass <= choices.length && left.length; pass++) {
    const blocked: ReviewChoice[] = [];
    let accepted = 0;
    for (const choice of left) {
      if (run.stopped()) return;
      const now = standing(choice, run.tasks());
      if (now !== 'pending') { run.step(choice.id, now); continue; }
      let outcome: AcceptOutcome = 'accepted';
      try { await run.send(choice); }
      catch (error) { outcome = outcomeOfError(error); }
      run.step(choice.id, outcome);
      if (outcome === 'grant') return;
      if (outcome === 'accepted') accepted++;
      if (outcome === 'blocked') blocked.push(choice);
    }
    if (!accepted) return;
    left = blocked;
  }
}
