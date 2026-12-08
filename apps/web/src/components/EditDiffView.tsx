// t-4362 (a): an edit request's change as Needs you's frame draws it: the file, how many lines it adds and removes, then its lines, the
// removed ones red with "−" and the added green with "+" (shape and colour, as the Changes view draws them). What is drawn is
// `editDiff` of the request's own input only. Every line goes through `visible` (W001): a hidden or direction-changing character shows as
// its escape, and the card says the change holds some, so the lines read the way they would run.
import { t } from '../i18n';
import type { EditDiff, EditLine } from '../net/editDiff';
import { hasHidden, visible } from '../net/hidden';

const ROW: Record<EditLine['kind'], string> = { add: 'bg-finished/12 diff-bar-add', del: 'bg-removed/12 diff-bar-del', ctx: '' };
const SIGN: Record<EditLine['kind'], string> = { add: '+', del: '−', ctx: ' ' };
const SIGN_TONE: Record<EditLine['kind'], string> = { add: 'text-finished', del: 'text-removed', ctx: 'text-muted' };

/** An edit's size, "+2 −1" (read aloud in words): the change's head here, and the ask line on Home and the phone (t-4479). */
export function EditCounts({ diff }: { diff: Pick<EditDiff, 'added' | 'removed'> }) {
  const counts = t('approval-diff-lines', { added: diff.added, removed: diff.removed });
  return <span className="approval-diff__count" title={counts}><span aria-hidden>+{diff.added} −{diff.removed}</span><span className="sr-only">{counts}</span></span>;
}

export function EditDiffView({ diff }: { diff: EditDiff }) {
  const hidden = hasHidden(diff.path) || diff.parts.some((p) => p.lines.some((l) => hasHidden(l.text)));
  return (
    <figure className="approval-diff" data-edit-diff="">
      <figcaption className="approval-diff__head">
        <bdi dir="ltr" className="approval-diff__path">{visible(diff.path)}</bdi>
        <EditCounts diff={diff} />
      </figcaption>
      {hidden && <p role="note" className="approval-diff__note">{t('code-hidden-characters')}</p>}
      {diff.whole && <p className="approval-diff__note">{t('approval-diff-whole')}</p>}
      {diff.parts.map((p, i) => (
        <div key={i} className="approval-diff__part">
          {p.every && <p className="approval-diff__note">{t('approval-diff-every')}</p>}
          <pre dir="ltr" className="approval-diff__lines">
            {p.lines.map((l, j) => (
              <div key={j} className={`approval-diff__line ${ROW[l.kind]}`} data-line={l.kind}>
                <span className={`approval-diff__sign ${SIGN_TONE[l.kind]}`}>{SIGN[l.kind]}</span>
                <span className="approval-diff__text">{visible(l.text) || ' '}</span>
              </div>
            ))}
          </pre>
        </div>
      ))}
    </figure>
  );
}
