import { useId, useLayoutEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { escapePreviewHint, type InspectionState } from '../net/previewInspection';
import { Button } from './kit';

type Review = Extract<InspectionState, { phase: 'review' }>;

const MAX_INSTRUCTION = 8192;

export function PreviewReview({ review, instruction, changeInstruction, machineName, isCurrent, cancel }: {
  review?: Review;
  instruction: string;
  changeInstruction: (value: string) => void;
  machineName: string;
  isCurrent: (target: Review['target']) => boolean;
  cancel: () => void;
}) {
  const title = useId();
  const field = useId();
  const textarea = useRef<HTMLTextAreaElement>(null);
  const [includeText, setIncludeText] = useState(true);
  const [copy, setCopy] = useState<'copied' | 'failed'>();
  const reviewedText = review && formatFeedback(review, instruction, includeText, machineName);
  useLayoutEffect(() => { if (review) textarea.current?.focus(); }, [review]);
  const copyText = async () => {
    if (!reviewedText || !review || !isCurrent(review.target)) return;
    try {
      await navigator.clipboard.writeText(reviewedText);
      if (isCurrent(review.target)) setCopy('copied');
    } catch {
      if (isCurrent(review.target)) setCopy('failed');
    }
  };

  return <section className="preview-review" aria-labelledby={title} onKeyDown={(event) => {
    if (event.key === 'Escape' && !event.nativeEvent.isComposing) { event.stopPropagation(); cancel(); }
  }}>
    <h2 id={title}>{t('preview-review-title')}</h2>
    {!review && <p className="muted">{t('preview-review-stale')}</p>}
    <label htmlFor={field}>{t('preview-review-instruction')}</label>
    <textarea id={field} ref={textarea} value={instruction} maxLength={MAX_INSTRUCTION} rows={2}
      onChange={(event) => { setCopy(undefined); changeInstruction(event.target.value); }} />
    {review && <>
      <p className="muted">{t('preview-review-untrusted')}</p>
      {review.element.text !== null && <label className="preview-review-include">
        <input type="checkbox" checked={includeText}
          onChange={(event) => { setCopy(undefined); setIncludeText(event.target.checked); }} />
        {t('preview-review-include')}
      </label>}
      <label htmlFor={`${field}-context`}>{t('preview-review-exact')}</label>
      <textarea id={`${field}-context`} className="preview-review-context" readOnly rows={6} value={reviewedText} />
      <p className="muted">{t('preview-review-copy-only')}</p>
    </>}
    <div className="preview-review-actions">
      <Button size="sm" onClick={cancel}>{t('preview-review-cancel')}</Button>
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
