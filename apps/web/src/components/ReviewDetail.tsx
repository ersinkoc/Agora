import { useContext } from 'react';
import { flowKey } from '../flows/flowSource';
import { t } from '../i18n';
import { waitsForReview } from '../net/boardEdit';
import type { ReviewEntry } from '../net/homeQueue';
import { visibleText } from '../net/untrustedText';
import { visible } from '../net/view';
import { MainHead } from '../shell/mainHead';
import { BoardEditContext } from './boardContexts';
import { BoardReview } from './BoardReview';
import { Icon } from './Icon';

/** A report in Review, whole: who reported what, then the report with Accept and Return to Backlog (the Board's own, BoardReview).
 *  Home's page in the window and on the phone (t-19180), whose bar already says Review: `bare` leaves that tag out. */
export function ReviewDetail({ entry: { board, task }, bare }: { entry: ReviewEntry; bare?: boolean }) {
  const editing = useContext(BoardEditContext);
  const writer = board.writer?.id;
  const cardApi = writer ? editing?.machine?.(writer) : editing;
  // ADR-0195: a report on a task that builds on one not accepted yet waits; which one is read from the task's details, as the Board does.
  const waits = waitsForReview(task.fields, cardApi);
  const read = cardApi?.read;
  // A dependency this board does not show (archived, or on another board) is not named: it may be done there.
  const statusOf = (id: string) => board.tasks.find((x) => x.taskId === id)?.status;
  const blockedBy = waits && read ? async () => (await read(board.projectId, task.taskId)).dependsOn?.find((id) => { const s = statusOf(id); return !!s && s !== 'done'; }) : undefined;
  return <>
    <MainHead lead={<Icon name="check" className="size-5 text-muted" />} title={visibleText(task.title)} facts={[board.project, task.owner].filter(Boolean).map((s) => visible(s)).join(' · ')}
      state={bare ? undefined : <span className="kit-tag">{t('board-review-label')}</span>} />
    <BoardReview key={(task.review.reportRevision ?? task.review.revision).toString()} projectId={board.projectId} taskId={task.taskId} review={task.review}
      writer={writer} frozen={board.frozen} waits={waits} blockedBy={blockedBy} flowKey={flowKey(board)} flowRun={task.flowRun} />
  </>;
}
