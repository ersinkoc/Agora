import { createContext, useContext, useEffect, useRef, useState } from 'react';
import { agora } from '../gen/agora.js';
import { t } from '../i18n';
import { visible, type TaskReviewModel } from '../net/view';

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
} | undefined>(undefined);

export function BoardReview({ projectId, taskId, review, writer, frozen }: {
  projectId: string; taskId: string; review: TaskReviewModel; writer?: string; frozen?: boolean;
}) {
  const api = useContext(BoardReviewContext);
  const [report, setReport] = useState<Report>();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<'read' | 'decision'>();
  const [submitted, setSubmitted] = useState(false);
  const reqGen = useRef(0);
  const busyRef = useRef(false);
  useEffect(() => {
    reqGen.current++;
    busyRef.current = false;
    setReport(undefined);
    setBusy(false);
    setProblem(undefined);
    setSubmitted(false);
  }, [projectId, taskId, writer, (review.reportRevision ?? review.revision).toString()]);
  useEffect(() => () => { reqGen.current++; busyRef.current = false; }, []);
  if (!api || (writer && !api.readLocal)) return null;
  const request = { projectId, taskId, reportRevision: review.reportRevision ?? review.revision };
  const mayDecide = !frozen && (writer ? !!api.decideLocal : !!api.decide);
  const awaitingGrant = !!writer && !!api.localGrantPending?.(writer, request);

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
      if (reqGen.current === gen) setProblem('read');
    }
    finally {
      if (reqGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  }

  async function decide(decision: Decision) {
    if (!api || !mayDecide || !report || busyRef.current || submitted || awaitingGrant || review.state !== 'pending') return;
    const gen = ++reqGen.current;
    busyRef.current = true;
    setBusy(true);
    setProblem(undefined);
    try {
      if (writer) await api.decideLocal?.(writer, { ...request, decision });
      else await api.decide?.({ ...request, decision });
      if (reqGen.current === gen) setSubmitted(true);
    } catch (error) {
      if (reqGen.current === gen && (error as { code?: string })?.code !== 'approval.grant_required') setProblem('decision');
    }
    finally {
      if (reqGen.current === gen) { busyRef.current = false; setBusy(false); }
    }
  }

  const decisions = agora.v1.TaskReviewDecision;
  return <div className="grid min-w-0 gap-1.5 border-t border-line pt-1.5 text-sm">
    {!report && <button type="button" className="kit-btn kit-btn--ghost min-h-11 w-fit" disabled={busy}
      onClick={() => void read()}>{t('board-review-read')}</button>}
    {report && <>
      <p className="m-0 whitespace-pre-wrap [overflow-wrap:anywhere]" dir="auto">{visible(report.summary ?? '')}</p>
      {!!report.refs?.length && <ul className="m-0 grid gap-1 break-all ps-4 text-xs text-muted">
        {report.refs.map((ref, i) => <li key={i} dir="auto">{visible(ref)}</li>)}
      </ul>}
      {mayDecide && review.state === 'pending' && <div className="flex flex-wrap gap-1">
        <button type="button" className="kit-btn kit-btn--ghost min-h-11" disabled={busy || submitted || awaitingGrant}
          onClick={() => void decide(decisions.TASK_REVIEW_DECISION_RETURN)}>{t('board-review-return')}</button>
        <button type="button" className="kit-btn kit-btn--primary min-h-11" disabled={busy || submitted || awaitingGrant}
          onClick={() => void decide(decisions.TASK_REVIEW_DECISION_ACCEPT)}>{t('board-review-accept')}</button>
      </div>}
    </>}
    {problem && <span role="alert">{t(`board-review-${problem}-failed`)}</span>}
  </div>;
}
