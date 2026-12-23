// t-4271 (the t-4232 gap audit, item 5; notes-199.md "Needs you"): Needs you's main area draws the chosen request whole, as the request
// frame's full density draws it in Review and the attention dialog, here in place: the ask and its full text (open, never cut), how long it
// waited and how long is left (t-4362 (a): its machine and project beside the title, an edit drawn as its lines), then Deny, "Allow always" where the request offers it (ADR-0101) and Allow. A start or a switch is drawn as
// Review draws it (all it asks for before Allow). Display only: the answers are the same device-signed ones, through the same guards (T44):
// - a plain request and a start answer through `useAnswerGuard` in the window's holds: one answer anywhere (the right sidebar, Home, a
//   pane) holds it here and the other way round, and the 600 ms dwell starts again whenever what is shown changes (another request
//   chosen or opened first: the caller keys this by the request's id), the link comes back or the person returns;
// - a switch keeps the switch's own guards (`useSkipAnswer`, with Review's waiting Deny);
// - nothing takes the focus when a row is chosen, and a viewer's window (no `onResolve`) or a down link shows it with no live answers.
// t-4418 (R5-1, the round 4 close audit's gap 1, the frame's Needs you): a plain request is the page, not a request card in a column. Its
// ask is the main area's title, with where it runs and when it asked beside it ("laptop · shop-api · asked 8 min ago", and the time
// left when it expires); under it one card across the width holds the change (an edit's file and lines, `editDiff` of the request's own
// input; anything else its ask whole), the input as it came one click away (open when no lines were drawn), and the answers at its foot.
// The kind is said by the title and the file by the change, each once. A start and a switch keep Review's forms, in a column.
// t-4478 (R6-4, the round 5 close audit's gap 3): the change is that card's own body, not a framed box inside it: the file and its counts
// head the card, the lines are one box, and with lines drawn the input as it came ("Full request") sits in the card's foot, under the
// answers. Display only: the answers, their guards and their order are unchanged.
import { useId, useMemo, type ReactNode } from 'react';
import { AskChoices, AskFiles, CutNote, FullRequest, LeftOut, SaysNothing, type RequestAgent } from '../components/ApprovalCard';
import { AlwaysNote, AlwaysOnly, alwaysNoteId } from '../components/AllowAlways';
import { AnswerButtons, askKind, askTitle } from '../components/ApprovalRequest';
import { useAskTimes } from '../components/AskTimes';
import { EditDiffView } from '../components/EditDiffView';
import { Icon } from '../components/Icon';
import { ReviewStart } from '../components/ReviewRequest';
import { SkipApproval, SkipUnknown } from '../components/SkipApproval';
import { ApprovalTrustNotice } from '../components/TrustHint';
import { requestShown, useAnswerGuard, type AnswerResult } from '../components/useAnswerGuard';
import type { StartChoice } from '../components/StartApproval';
import { t } from '../i18n';
import { approvalName } from '../net/approvalText';
import { editDiff } from '../net/editDiff';
import { detailText } from '../net/tool';
import { visible, type ApprovalModel } from '../net/view';

export type NeedsResolve = (approved: boolean, choice?: StartChoice, always?: boolean) => AnswerResult;

export function NeedsRequest({ approval: x, agent, project, stale, onResolve, onOpen }: {
  approval: ApprovalModel;
  agent?: RequestAgent;
  // The asking agent's project, beside the title after its machine (t-4362 (a)).
  project?: string;
  stale: boolean;
  onResolve?: NeedsResolve;
  onOpen?: () => void;
}) {
  const column = (form: ReactNode) => <div className="max-w-3xl p-4">{form}</div>;
  if (x.skipUnknown && !x.skip) return column(<SkipUnknown approval={x} density="full" />);
  if (x.skip) return column(<SkipApproval approval={x} density="full" denyWaits busy={stale} onResolve={onResolve ? (ok) => onResolve(ok) : undefined} />);
  if (x.start) return column(<ReviewStart approval={x} agent={agent} stale={stale} onResolve={onResolve ? (ok, choice) => onResolve(ok, choice) : undefined} />);
  return <NeedsPage approval={x} agent={agent} project={project} stale={stale} onResolve={onResolve} onOpen={onOpen} />;
}

function NeedsPage({ approval: x, agent, project, stale, onResolve, onOpen }: Parameters<typeof NeedsRequest>[0]) {
  const guard = useAnswerGuard([x.id], (status) => JSON.stringify([requestShown(x, agent), status(x.id)]), stale);
  const times = useAskTimes(x);
  const titleId = useId();
  const why = `approval-stale-${useId()}`;
  const isEdit = askKind(x) === 'edit';
  const diff = useMemo(() => (isEdit && x.detail ? editDiff(x.detail) : undefined), [isEdit, x.detail]);
  const name = visible(agent?.name || approvalName(x));
  const d = x.detail ? detailText(x.detail) : '';
  const ask = visible(d ? `${x.action} · ${d}` : x.action);
  const sent = guard.status(x.id) === 'sent';
  const off = { disabled: guard.stale, 'aria-disabled': !guard.canAnswer(x.id) || undefined, 'aria-describedby': guard.stale ? why : undefined };
  const answer = onResolve ? (ok: boolean, always?: boolean) => guard.answer(x.id, () => (always ? onResolve(true, undefined, true) : onResolve(ok))) : undefined;
  const where = [x.machineName?.trim(), project?.trim()].filter((f): f is string => !!f).map(visible).join(' · ');
  const facts = [where, times.waited && t('needs-asked-ago', { time: times.waited })].filter(Boolean).join(' · ');
  return (
    <section className="needs-page" aria-labelledby={titleId} data-needs-page="">
      <header className="needs-page__head">
        <div className="needs-page__ask">
          <h2 id={titleId} className="needs-page__title">{askTitle(x, name)}</h2>
          {(facts || times.left) && <p className="needs-page__facts" data-needs-facts=""><bdi>{facts}</bdi>{facts && times.left ? ' · ' : ''}{times.left &&
            <span className={times.lastMinute ? 'text-needs-you' : undefined} data-ask-left={times.lastMinute ? 'last' : ''}>{times.left}</span>}</p>}
        </div>
        {onOpen && <button type="button" className="ide-iconbtn needs-page__open" onClick={onOpen} aria-label={t('approval-open-agent', { name })} title={t('approval-open-agent', { name })}>
          <Icon name="chevron" className="rtl:rotate-180" /></button>}
      </header>
      <div className="needs-page__card" data-needs-card="">
        {diff ? <EditDiffView diff={diff} /> : <p className="approval-req__what"><span className="approval-req__cmd" dir="auto">{ask}</span></p>}
        <SaysNothing approval={x} />
        {x.detail && !diff && <AskFiles detail={x.detail} />}
        {x.detail && !diff && <LeftOut detail={x.detail} />}
        {x.detail && !diff && <FullRequest detail={x.detail} open />}
        <CutNote approval={x} />
        {/* ADR-0101: "Allow always" only when the request offers it; in the place of Allow (the primary) when it offers nothing else. */}
        <AlwaysOnly approval={x} />
        {answer && guard.stale && <p id={why} className="m-0 text-xs text-muted">{t('fleet-stale-no-answer')}</p>}
        {answer && sent && <p role="status" className="m-0 text-xs text-muted">{t('approval-sent')}</p>}
        {x.detail && !diff && <AskChoices detail={x.detail} answers={!!onResolve} />}
        {answer && <div className="needs-page__answers" data-needs-answers="">
          <AnswerButtons approval={x} size="sm" off={off} alwaysNote={alwaysNoteId(x, 'main')}
            onDeny={() => answer(false)} onAllow={() => answer(true)} onAlways={() => answer(true, true)} />
        </div>}
        {answer && <ApprovalTrustNotice approvalId={x.id} />}
        {x.always && <AlwaysNote approval={x} surface="main" className="needs-page__note" />}
        {diff && x.detail && detailText(x.detail) !== x.detail && <div className="needs-page__foot" data-needs-foot=""><FullRequest detail={x.detail} open={false} /></div>}
      </div>
    </section>
  );
}
