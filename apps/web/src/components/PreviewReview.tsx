import { writeClipboardText } from '../net/clipboard';
import { useId, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { PreviewFeedback } from '../net/previewFeedback';
import type { MachineModel } from '../net/view';
import { escapePreviewHint, type InspectionState } from '../net/previewInspection';
import { PreviewFeedbackDelivery } from './PreviewFeedbackDelivery';
import type { PreviewReviewSession } from './previewReviewSession';
import { Button } from './kit';

type Review = Extract<InspectionState, { phase: 'review' }>;

const MAX_INSTRUCTION = 8192;
const MAX_SUMMARY = 80;

export function PreviewReview({ review, session, machineName, isCurrent, cancel, agents, machines, feedback, hidden, inline }: {
  review?: Review;
  session: PreviewReviewSession;
  machineName: string;
  isCurrent: (target: Review['target']) => boolean;
  cancel: (reason?: 'escape') => void;
  agents: readonly AgentTileModel[];
  machines: readonly MachineModel[];
  feedback?: PreviewFeedback;
  hidden: boolean;
  inline: boolean;
}) {
  const title = useId();
  const field = useId();
  const textarea = useRef<HTMLTextAreaElement>(null);
  const [includeText, setIncludeText] = useState(true);
  const { instruction, delivery, busy } = useSyncExternalStore(session.subscribe, session.getSnapshot);
  const [copy, setCopy] = useState<'copied' | 'failed'>();
  const label = includeText && review?.element.text ? Array.from(review.element.text) : [];
  const summary = escapePreviewHint(label.slice(0, MAX_SUMMARY).join(''));
  const reviewedText = review && formatFeedback(review, instruction, includeText, machineName);
  const currentText = useRef(reviewedText);
  useLayoutEffect(() => { currentText.current = reviewedText; }, [reviewedText]);
  const target = review?.target;
  const source = useMemo(() => target && ({ nodeId: target.node, forwardId: target.forward }), [target]);
  useLayoutEffect(() => {
    setCopy(undefined);
    if (review) textarea.current?.focus();
  }, [review]);
  const copyText = async () => {
    if (!reviewedText || !review || !isCurrent(review.target)) return;
    try {
      await writeClipboardText(reviewedText);
      if (currentText.current === reviewedText && isCurrent(review.target)) setCopy('copied');
    } catch {
      if (currentText.current === reviewedText && isCurrent(review.target)) setCopy('failed');
    }
  };

  return <section className={inline ? 'preview-review preview-review--inline' : 'preview-review'} hidden={hidden || !review && !instruction && !delivery && !busy} aria-labelledby={title} onKeyDown={(event) => {
    if (event.key === 'Escape' && !event.nativeEvent.isComposing) { event.stopPropagation(); cancel('escape'); }
  }}>
    <h2 id={title}>{t('preview-review-title')}</h2>
    {!review && <p className="muted">{t('preview-review-stale')}</p>}
    <label htmlFor={field}>{t('preview-review-instruction')}</label>
    <textarea className="kit-textarea min-w-0" id={field} ref={textarea} value={instruction} maxLength={MAX_INSTRUCTION} rows={2}
      onChange={(event) => { setCopy(undefined); session.update({ instruction: event.target.value }); }} />
    {review && <>
      <p className="preview-review-selected">{t('preview-review-element')} <code>{review.element.tag}</code>
        {summary && <> <bdi>{summary}{(label.length > MAX_SUMMARY || review.element.textTruncated) && '…'}</bdi></>}
      </p>
      <p className="muted">{t('preview-review-untrusted')}</p>
      {review.element.text !== null && <label className="preview-review-include">
        <input type="checkbox" checked={includeText}
          onChange={(event) => { setCopy(undefined); setIncludeText(event.target.checked); }} />
        {t('preview-review-include')}
      </label>}
      <label htmlFor={`${field}-context`}>{t('preview-review-exact')}</label>
      <textarea id={`${field}-context`} className="kit-textarea min-w-0 preview-review-context" readOnly rows={6} value={reviewedText} />
    </>}
    <PreviewFeedbackDelivery agents={agents} machines={machines} feedback={feedback} source={source} text={reviewedText}
      session={session} stillReviewed={() => !!target && isCurrent(target)} />
    <div className="preview-review-actions">
      <Button size="sm" onClick={() => cancel()}>{t('preview-review-cancel')}</Button>
      <Button size="sm" variant="primary" disabled={!reviewedText} onClick={() => void copyText()}>{t('preview-review-copy')}</Button>
    </div>
    {copy && <p role="status">{t(`preview-review-${copy}`)}</p>}
  </section>;
}

function formatFeedback({ element, target }: Review, instruction: string, includeText: boolean, machineName: string): string {
  const escaped = (value: string | null) => value === null ? null : escapePreviewHint(value);
  // Serialize only the known fields. The page cannot add an instruction or assign the source.
  const source = {
    machine: escaped(machineName), node: escaped(target.node), forward: escaped(target.forward),
    frameCssPx: { width: target.width, height: target.height },
  };
  const page = {
    tag: element.tag, role: escaped(element.role), selector: escaped(element.selector),
    ...(includeText ? { text: escaped(element.text), textTruncated: element.textTruncated } : {}),
    path: escaped(element.path), pathTruncated: element.pathTruncated, rect: element.rect,
  };
  const note = instruction.split(/[\n\t]/u);
  const separators = instruction.match(/[\n\t]/gu) ?? [];
  const exactInstruction = note.map((part, index) => escapePreviewHint(part) + (separators[index] ?? '')).join('');
  return [
    exactInstruction,
    [t('preview-feedback-source'), JSON.stringify(source)].join('\n'),
    [t('preview-feedback-context'), JSON.stringify(page, null, 2)].join('\n'),
  ].filter(Boolean).join('\n\n');
}
