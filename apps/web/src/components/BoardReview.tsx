import { createContext, useContext, useEffect, useId, useLayoutEffect, useRef, useState, type ContextType, type KeyboardEvent as ReactKeyboardEvent } from 'react';
import { agora } from '../gen/agora.js';
import { t } from '../i18n';
import { ATTENTION_DWELL_MS } from '../net/attention';
import { visible, type TaskReviewModel } from '../net/view';
import { TaskRefText } from './TaskRef';
import { taskNumberOf } from './TaskNumber';
import { safeLink } from '../terminal/links';
import type { TaskFlowRun } from '../flows/flow';
import { AnswerButton } from './AnswerButton';
import { useFlowReview } from '../flows/flowReview';
import { RETURN_NOTE_MAX_BYTES } from '../net/boardEdit';

type Read = agora.v1.TaskReviewRead.$Properties;
type Decide = agora.v1.TaskReviewDecide.$Properties;
type Report = agora.v1.TaskReviewReport.$Properties;
type Decision = agora.v1.TaskReviewDecision;

export const BoardReviewContext = createContext<{
  read: (request: Read) => Promise<Report>;
  decide?: (request: Decide) => Promise<void>;
  readLocal?: (writer: string, request: Read) => Promise<Report>;
  decideLocal?: (writer: string, request: Decide) => Promise<void>;
  localGrantPending?: (writer: string, request: Read) => boolean;
  /** ADR-0125 Amendment E: whether the board's writer keeps a Return's words (`board.review_note.v1`): the hub's, or a machine's own. */
  notes?: boolean;
  notesLocal?: (writer: string) => boolean;
} | undefined>(undefined);

/** What is wrong with a Return's words, as the writer would refuse them: too many UTF-8 bytes, or a control character other than a line
 *  break (refused, not dropped). */
export function returnNoteProblem(note: string): 'long' | 'control' | undefined {
  if (new TextEncoder().encode(note).length > RETURN_NOTE_MAX_BYTES) return 'long';
  // eslint-disable-next-line no-control-regex -- the control characters are what is looked for
  return /[\u0000-\u0009\u000b-\u001f\u007f-\u009f]/.test(note) ? 'control' : undefined;
}

type ReviewApi = NonNullable<ContextType<typeof BoardReviewContext>>;

/** Whether this window may accept or return the task's review here: the same rule the review's own buttons follow. */
export function reviewMayDecide(api: ReviewApi | undefined, writer: string | undefined, frozen: boolean | undefined): boolean {
  if (!api || (writer && !api.readLocal)) return false;
  return !frozen && (writer ? !!api.decideLocal : !!api.decide);
}

/** A request from the card's "Move to" menu (t-3918): read the report if it is not read yet, then put focus on Accept (Done) or Return
 *  (Backlog). The person still decides with that button; `n` grows with each request. */
export type ReviewAsk = { decision: 'accept' | 'return'; n: number; /** ADR-0163: what follows a Return this ask led to (To do's stage). */ then?: () => Promise<void> };

export function BoardReview({ projectId, taskId, review, writer, frozen, ask, inline, waits, blockedBy, flowKey, flowRun, readLabel }: {
  projectId: string; taskId: string; review: TaskReviewModel; writer?: string; frozen?: boolean; ask?: ReviewAsk;
  readLabel?: React.ReactNode;
  flowKey?: string;
  flowRun?: TaskFlowRun;
  /** t-10701: read in a list's row (Accept several): no rule above it, and a small Read report. */
  inline?: boolean;
  /** ADR-0195: the task builds on one not accepted yet, so Accept waits: it stays readable and focusable, says why, and sends nothing. */
  waits?: boolean;
  /** ADR-0195: which task that is (its id), read once the report is shown; without it the reason names none. */
  blockedBy?: () => Promise<string | undefined>;
}) {
  const api = useContext(BoardReviewContext);
  const hasApi = !!(api && (!writer || api.readLocal));
  const [report, setReport] = useState<Report>();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<'read' | 'decision'>();
  const [submitted, setSubmitted] = useState(false);
  const reqGen = useRef(0);
  const busyRef = useRef(false);
  const [focusOn, setFocusOn] = useState<ReviewAsk['decision']>();
  const acceptButton = useRef<HTMLButtonElement>(null);
  const returnButton = useRef<HTMLButtonElement>(null);
  const [first, setFirst] = useState<string>();
  const [note, setNote] = useState('');
  const noteId = useId();
  const waitsId = useId();
  const flowId = useId();
  const returnId = useId();
  const { notice: flowNotice, onReturn } = useFlowReview(flowKey, flowRun, !!review.byPerson, !!report && review.state === 'pending');
  // Late flow details can move both buttons under a finger. Only pause an already open report.
  const openReport = useRef<Report | undefined>(undefined);
  const [settling, setSettling] = useState(false);
  useLayoutEffect(() => {
    const changed = !!report && openReport.current === report;
    openReport.current = report;
    setSettling(changed);
    if (!changed) return;
    const timer = setTimeout(() => setSettling(false), ATTENTION_DWELL_MS);
    return () => clearTimeout(timer);
  }, [report, flowNotice, onReturn]);
  useEffect(() => {
    setFirst(undefined);
    if (!waits || !blockedBy) return;
    let live = true;
    blockedBy().then(id => { if (live) setFirst(id); }, () => undefined);
    return () => { live = false; };
  }, [waits, taskId, (review.reportRevision ?? review.revision).toString()]); // eslint-disable-line react-hooks/exhaustive-deps -- one read per report
  useEffect(() => {
    reqGen.current++;
    busyRef.current = false;
    setReport(undefined);
    setBusy(false);
    setProblem(undefined);
    setSubmitted(false);
    setFocusOn(undefined);
    setNote('');
  }, [projectId, taskId, writer, (review.reportRevision ?? review.revision).toString(), hasApi]);
  useEffect(() => () => { reqGen.current++; busyRef.current = false; }, []);
  const afterReturn = useRef<ReviewAsk['then']>(undefined);
  useEffect(() => {
    if (!ask || !reviewMayDecide(api, writer, frozen)) return;
    afterReturn.current = ask.then;
    setFocusOn(ask.decision);
    if (!report) void read();
  }, [ask?.n]); // eslint-disable-line react-hooks/exhaustive-deps -- one request per `n`
  useEffect(() => {
    if (!report || !focusOn) return;
    (focusOn === 'accept' ? acceptButton : returnButton).current?.focus();
    setFocusOn(undefined);
  }, [report, focusOn]);
  if (!api || (writer && !api.readLocal)) return readLabel ?? null;
  const request = { projectId, taskId, reportRevision: review.reportRevision ?? review.revision };
  const mayDecide = !review.reviews && reviewMayDecide(api, writer, frozen);
  const awaitingGrant = !!writer && !!api.localGrantPending?.(writer, request);
  // Amendment E item 1: a row of a list (Accept several) returns as before, with no box.
  const takesNote = !inline && (writer ? !!api.notesLocal?.(writer) : !!api.notes);
  // The words as typed are checked, before any trim: a tab at either end is refused, never dropped (agent-205's finding).
  const noteProblem = takesNote ? returnNoteProblem(note) : undefined;
  const words = takesNote ? note.trim() : '';

  async function read() {
    if (!api || busyRef.current) return;
    const gen = ++reqGen.current;
    busyRef.current = true;
    setBusy(true);
    setProblem(undefined);
    try {
      const next = writer ? await api.readLocal?.(writer, request) : await api.read(request);
      if (reqGen.current === gen) setReport(next);
    }
    catch {
      if (reqGen.current === gen) { setProblem('read'); setFocusOn(undefined); }
    }
    finally {
      if (reqGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  }

  async function decide(decision: Decision) {
    if (!api || !mayDecide || !report || settling || busyRef.current || submitted || awaitingGrant || review.state !== 'pending') return;
    if (waits && decision === agora.v1.TaskReviewDecision.TASK_REVIEW_DECISION_ACCEPT) return;
    const returning = decision === agora.v1.TaskReviewDecision.TASK_REVIEW_DECISION_RETURN;
    if (returning && noteProblem) return;
    // Words go with a Return only, and only to a writer that keeps them.
    const sent = returning && words ? { ...request, decision, returnNote: words } : { ...request, decision };
    const gen = ++reqGen.current;
    busyRef.current = true;
    setBusy(true);
    setProblem(undefined);
    try {
      if (writer) await api.decideLocal?.(writer, sent);
      else await api.decide?.(sent);
      if (reqGen.current === gen) setSubmitted(true);
      const then = afterReturn.current;
      afterReturn.current = undefined;
      if (then && decision === agora.v1.TaskReviewDecision.TASK_REVIEW_DECISION_RETURN) await then().catch(() => undefined);
    } catch (error) {
      if (reqGen.current === gen && (error as { code?: string })?.code !== 'approval.grant_required') setProblem('decision');
    }
    finally {
      if (reqGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  }

  const decisions = agora.v1.TaskReviewDecision;
  // t-3918: focus can land here from the card's "Move to" while Enter is still down; a held key's repeats never press the button, so
  // the decision is always a fresh press.
  const noRepeat = (event: ReactKeyboardEvent<HTMLButtonElement>) => { if (event.repeat) event.preventDefault(); };
  return <div className={`grid min-w-0 gap-1.5 text-sm ${inline ? '' : 'border-t border-line pt-1.5'}`}>
    {review.reviews && <p className="m-0 text-caption text-ink wrap-anywhere" data-review-of="">
      <TaskRefText text={t('board-review-of', { id: review.reviews })} project={projectId} />
    </p>}
    {!review.reviews && review.state === 'pending' && flowNotice && <p id={flowId} className="m-0 text-caption text-muted" data-review-flow="">{flowNotice}</p>}
    {report && mayDecide && review.state === 'pending' && onReturn && <p id={returnId} data-review-return-route="" className="m-0 text-caption text-muted wrap-anywhere">{onReturn}</p>}
    {/* ADR-0195: said before the report is read too, so the person knows which task comes first. */}
    {mayDecide && review.state === 'pending' && waits && <p id={waitsId} className="m-0 text-caption text-muted" data-review-waits="">
      {first && taskNumberOf(first)
        ? <TaskRefText text={t('board-review-accept-first', { id: taskNumberOf(first) ?? '' })} project={projectId} shown={text => text} />
        : t('board-review-accept-first-any')}
    </p>}
    {!report && <button type="button" className={`kit-btn kit-btn--ghost w-fit ${inline ? 'kit-btn--sm -ms-2' : 'min-h-11'}`} disabled={busy}
      onClick={() => void read()}>{readLabel ?? t('board-review-read')}</button>}
    {report && <>
      <p className="m-0 whitespace-pre-wrap [overflow-wrap:anywhere]" dir="auto">{visible(report.summary ?? '')}</p>
      {!!report.refs?.length && <ul className="m-0 grid gap-1 break-all ps-4 text-xs text-muted">
        {report.refs.map((ref, i) => {
          // A pull request or commit named by its web address opens; any other reference is its text (t-15999).
          const href = safeLink(ref.trim());
          return <li key={i} dir="auto">{href ? <a href={href} target="_blank" rel="noopener noreferrer" title={href} className="text-accent underline underline-offset-2">{visible(ref)}</a> : visible(ref)}</li>;
        })}
      </ul>}
      {mayDecide && review.state === 'pending' && takesNote && <label className="grid min-w-0 gap-1 text-caption text-muted" data-review-note="">
        {t('board-review-return-note')}
        <textarea value={note} rows={2} dir="auto" disabled={busy || submitted || awaitingGrant} aria-describedby={noteId}
          aria-invalid={noteProblem ? true : undefined} className="kit-textarea min-w-0 min-h-11 w-full resize-y text-sm"
          onChange={(event) => setNote(event.target.value)} />
        <span id={noteId} role={noteProblem ? 'alert' : undefined}>
          {noteProblem ? t(`board-review-return-note-${noteProblem}`) : t('board-review-return-note-hint')}
        </span>
      </label>}
      {mayDecide && review.state === 'pending' && <div className="flex flex-wrap gap-1">
        <AnswerButton ref={returnButton} variant="ghost" aria-disabled={settling || !!noteProblem || undefined} aria-describedby={[onReturn ? returnId : '', takesNote ? noteId : ''].filter(Boolean).join(' ') || undefined} className="min-h-11" onKeyDown={noRepeat} disabled={busy || submitted || awaitingGrant}
          onClick={() => void decide(decisions.TASK_REVIEW_DECISION_RETURN)}>{t('board-review-return')}</AnswerButton>
        <AnswerButton ref={acceptButton} variant="primary" className="min-h-11"
          onKeyDown={noRepeat} disabled={busy || submitted || awaitingGrant} aria-disabled={settling || waits || undefined} aria-describedby={[waits ? waitsId : '', flowNotice ? flowId : ''].filter(Boolean).join(' ') || undefined}
          onClick={() => void decide(decisions.TASK_REVIEW_DECISION_ACCEPT)}>{t('board-review-accept')}</AnswerButton>
      </div>}
    </>}
    {problem && <span role="alert">{t(`board-review-${problem}-failed`)}</span>}
  </div>;
}
