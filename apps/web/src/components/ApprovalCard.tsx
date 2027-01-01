import { AnswerButton } from './AnswerButton';
import { useId, useLayoutEffect, useRef } from 'react';
import { AskTimes, useAskTimes } from './AskTimes';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { approvalName } from '../net/approvalText';
import { decidableInline } from '../net/fleet';
import { askSays, detailText, readDetail, saysNothing } from '../net/tool';
import { visible, type ApprovalModel } from '../net/view';
import { kindOf } from './AgentTile';
import { AlwaysNote, AlwaysOnly, alwaysNoteId, type AlwaysSurface } from './AllowAlways';
import { ApprovalRequest, AnswerButtons, ASK_ICON, askKind, askTitle, askWants, type ApprovalDensity, PINNED_ANSWERS_REM, useBelowRem, useNarrowPane, usePinnedRow } from './ApprovalRequest';
import { plain } from './boardColumns';
import { Icon } from './Icon';
import { MiddleEllipsis } from './MiddleEllipsis';
import { AgentAvatar, Button } from './kit';
import { ReviewableRequest } from './ReviewRequest';
import type { StartChoice } from './StartApproval';
import { ApprovalTrustNotice } from './TrustHint';
import { requestShown, useAnswerGuard, type AnswerGuard, type AnswerResult } from './useAnswerGuard';

// The short form names the command or file; what the agent asked for, in full, stays one click (or key) away before Allow.
export function FullRequest({ detail, open }: { detail: string; open?: boolean }) {
  if (detailText(detail) === detail) return null;
  return (
    <details className="text-xs text-muted" open={open}>
      <summary className="min-h-6 cursor-pointer leading-6">{t('approval-full-request')}</summary>
      <pre dir="ltr" className="m-0 mt-1 max-h-48 overflow-auto font-mono break-all whitespace-pre-wrap">{visible(detail)}</pre>
    </details>
  );
}

/** F518768: what the well-known fields of agents' tools are called here. Matched exactly; any other name is the agent's own word. */
const FIELD_WORDS = new Map<string, string>([
  ...['old_string', 'old_str', 'oldText'].map((k): [string, string] => [k, 'approval-field-old']),
  ...['new_string', 'new_str', 'newText'].map((k): [string, string] => [k, 'approval-field-new']),
  ['content', 'approval-field-content'],
  ...['cwd', 'workdir', 'working_directory'].map((k): [string, string] => [k, 'approval-field-folder']),
  ['env', 'approval-field-env'],
  ...['timeout', 'timeout_ms'].map((k): [string, string] => [k, 'approval-field-timeout']),
  ['replace_all', 'approval-field-all'],
  ['run_in_background', 'approval-field-background'],
]);

const LEFT_NAMES = 6;
const LEFT_NAME_MAX = 32;

/** F518952: the short form of an ask names one thing; where the request holds more, this line under it names the rest, so nobody allows
 *  `ls` without a sign that it runs with another PATH. The names are the agent's own: each in a chip of its own, hidden characters as their
 *  codes (the strict rule), cut to one short line; what is past the last name is a number. A well-known name is said in words, outside a
 *  chip and with the name in its tooltip, unless another field of the request has the same word. The values stay in the full request. */
export function LeftOut({ detail }: { detail: string }) {
  const { left } = readDetail(detail);
  if (left.length === 0) return null;
  const more = left.length - LEFT_NAMES;
  return (
    <p className="approval-req__left" data-left-out={left.length}>
      <span>{t('approval-left-out')}</span>
      {left.slice(0, LEFT_NAMES).map((name, i, shown) => {
        const word = FIELD_WORDS.get(name);
        const comma = word && i < shown.length - 1 ? ',' : '';
        return word && left.filter((x) => FIELD_WORDS.get(x) === word).length === 1
          ? <span key={name}><span title={name} data-left-word="">{t(word)}</span>{comma}</span>
          : <code key={name} dir="auto" title={visible(name)}>{plain(name, LEFT_NAME_MAX) || '""'}</code>;
      })}
      {more > 0 && <span>{t('approval-left-out-more', { count: more })}</span>}
    </p>
  );
}

/** The ask itself, as one chip that wraps; an agent's plan (F518957) is a text of its own under what it is called, its lines as the agent
 *  wrote them and never as formatting: a plan's own marks could make it read as something else. `brief`: a card without Allow, where
 *  Review leads to the whole, holds a long one in a box, so its buttons stay near. */
export function AskWords({ approval: x, brief }: { approval: Pick<ApprovalModel, 'action' | 'detail'>; brief?: boolean }) {
  const { text, plan } = x.detail ? readDetail(x.detail) : { text: '', plan: undefined };
  return <>
    <p className="approval-req__what"><span className="approval-req__cmd" dir="auto">{visible(text && !plan ? `${x.action} · ${text}` : x.action)}</span></p>
    {plan && <div className={`approval-req__plan${brief ? ' approval-req__plan--brief' : ''}`} dir="auto" data-ask-plan="">{visible(text)}</div>}
  </>;
}

/** F518955: every file the request changes, where the agent's own words name only some of them or none. */
export function AskFiles({ detail }: { detail: string }) {
  const { files } = askSays(detail);
  if (files.length === 0) return null;
  const more = files.length - LEFT_NAMES;
  return (
    <p className="approval-req__left" data-ask-files={files.length}>
      <span>{t('approval-files')}</span>
      {files.slice(0, LEFT_NAMES).map((f) => <code key={f} dir="ltr">{visible(f)}</code>)}
      {more > 0 && <span>{t('approval-left-out-more', { count: more })}</span>}
    </p>
  );
}

/** F518956: a request that asks to choose. Its answers are shown by name, and the one Allow takes is said right above the button
 *  (`answers`: there is one here; a card that sends to Review has none). */
export function AskChoices({ detail, answers = true }: { detail: string; answers?: boolean }) {
  const { choices } = askSays(detail);
  if (!choices) return null;
  return (
    <div className="approval-req__choices" data-ask-choices="">
      <p className="m-0">{t('approval-choices')}</p>
      <ul>{choices.names.map((n) => <li key={n} dir="auto">{visible(n)}</li>)}</ul>
      {answers && <p className="approval-req__takes" data-allow-takes="">{t('approval-allow-takes', { name: visible(choices.takes) })}</p>}
    </div>
  );
}

/** F518954: a request that names a kind of call and nothing else says so in plain words. */
export function SaysNothing({ approval }: { approval: Pick<ApprovalModel, 'action' | 'detail'> }) {
  return saysNothing(approval) ? <p className="m-0 text-xs text-ink" data-says-nothing="">{t('approval-says-nothing')}</p> : null;
}

// K13 (the maintainer, 2026-12-03): the agent's words were cut before the card got them (the machine ends a cut with "…"), so the
// person sees only their start; the machine then offers a single answer only, never "always". Said plainly on the card.
export const requestCut = (x: Pick<ApprovalModel, 'action' | 'detail'>): boolean => x.detail.endsWith('\u2026') || x.action.endsWith('\u2026');

export function CutNote({ approval }: { approval: Pick<ApprovalModel, 'action' | 'detail'> }) {
  if (!requestCut(approval)) return null;
  return <p className="m-0 text-xs text-ink" data-request-cut="">{t('approval-request-cut')}</p>;
}

export type RequestAgent = Pick<AgentTileModel, 'accent' | 'kind' | 'name'> & { id?: string };

// A plain request where it can be answered (the side panel, above a terminal, above a chat's composer): the ask whole, as one mono chip
// that wraps and is never cut, the agent's full text one click away when the short form leaves something out, then Deny, "Allow always"
// where offered, and Allow. In a pane (`narrowable`), below 360 px it is drawn in the row density with the buttons under the text; nothing
// of the ask is cut there either (the pane is where Review leads). `guard` decides when the answers send (T44, `useAnswerGuard`): off
// during the dwell, while an answer goes and once it went, and while the link is down (with the reason under the ask). Above a chat's
// composer in a short pane it is one row (#1082, `usePinnedRow`): the ask whole with Deny and Allow where `decidableInline` allows and the
// pane is wide enough for them beside it, else the title and Review, which opens the whole card in place.
export function PlainRequest({ approval: x, density, surface, agent, alert, busy, narrowable, guard, onAnswer, onOpen, readFirst, onReview, twoLines }: {
  approval: ApprovalModel;
  density: ApprovalDensity;
  surface: AlwaysSurface;
  agent?: RequestAgent;
  alert?: boolean;
  busy?: boolean;
  narrowable?: boolean;
  guard: AnswerGuard;
  onAnswer?: (approved: boolean, always?: boolean) => void;
  onOpen?: () => void;
  // t-4475 (Home's rule, t-4419): the request cannot be read whole here, so the card answers no Allow: Review leads where it is drawn
  // (`onReview`; none: no Review) and Deny, which needs no reading, keeps the guard.
  readFirst?: boolean;
  onReview?: () => void;
  twoLines?: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const narrow = useNarrowPane(host, narrowable, guard.restart);
  const pin = usePinnedRow(guard.restart);
  const roomy = !useBelowRem(host, PINNED_ANSWERS_REM, 'width', pin.short);
  // The row's two forms put the buttons in different places: a change between them (the pane getting wider or narrower) restarts the dwell.
  const inline = pin.row && roomy && !!onAnswer && decidableInline(x);
  const drawnInline = useRef(inline);
  useLayoutEffect(() => { if (drawnInline.current !== inline) { drawnInline.current = inline; guard.restart(); } }, [inline, guard.restart]);
  const name = visible(agent?.name || approvalName(x));
  const d = x.detail ? detailText(x.detail) : '';
  const ask = visible(d ? `${x.action} · ${d}` : x.action);
  const why = `approval-stale-${useId()}`;
  const sent = guard.status(x.id) === 'sent';
  const off = { disabled: busy || guard.stale, 'aria-disabled': !guard.canAnswer(x.id) || undefined, 'aria-describedby': guard.stale ? why : undefined };
  const avatar = agent ? <AgentAvatar agentId={agent.id} accent={agent.accent || 'var(--agent-slate)'} kind={kindOf({ kind: agent.kind, name })} size="s" /> : undefined;
  const where = x.machineName?.trim() ? <bdi>{visible(x.machineName.trim())}</bdi> : undefined;
  if (pin.row) {
    // The button goes with the row: the card that opens takes the focus, so it is not lost to the page.
    const open = () => { pin.open(); if (typeof requestAnimationFrame === 'function') requestAnimationFrame(() => host.current?.focus()); };
    return (
      <div ref={host} tabIndex={-1} className="approval-req-host outline-none">
        <ApprovalRequest density="row" alert={alert} icon={ASK_ICON[askKind(x)]} avatar={avatar} title={askTitle(x, name)} where={where}
          className={inline ? undefined : 'approval-req--bar'} attrs={{ 'data-pinned-row': inline ? 'answer' : 'review' }}
          actions={inline
            ? <AnswerButtons approval={x} size="sm" off={off} onDeny={() => onAnswer?.(false)} onAllow={() => onAnswer?.(true)} />
            : <Button size="sm" variant="primary" aria-expanded={false} aria-label={t('approval-review-for', { name })} onClick={open}>{t('approval-review')}</Button>}>
          {inline && <p className="approval-req__what"><span className="approval-req__cmd" dir="auto">{ask}</span></p>}
          {inline && <CutNote approval={x} />}
          {inline && guard.stale && <p id={why} className="m-0 text-xs text-muted">{t('fleet-stale-no-answer')}</p>}
          {onAnswer && sent && <p role="status" className="m-0 text-xs text-muted">{t('approval-sent')}</p>}
          {onAnswer && <ApprovalTrustNotice approvalId={x.id} />}
        </ApprovalRequest>
      </div>
    );
  }
  // t-5391 (UI round 9, C): the side panel's card is narrow, and "codex · teal wants to run a command" took three lines there. Its title
  // is the agent alone, on one line, and the line under it what it wants, the time and where, on one line (each whole in its tooltip);
  // read aloud, the title is still the whole ask. Only the side panel asks for it (`twoLines`).
  const split = !!twoLines && !narrow;
  // F518957: a plan is read to its end before the answer, so the buttons are under it, never beside it.
  const under = narrow || (!split && !!x.detail && !!readDetail(x.detail).plan);
  return (
    <div ref={host} tabIndex={pin.short ? -1 : undefined} className={`approval-req-host${pin.short ? ' outline-none' : ''}`}>
      <ApprovalRequest density={under ? 'row' : density} stacked={under} alert={alert} icon={ASK_ICON[askKind(x)]}
        avatar={avatar}
        className={split ? 'approval-req--split' : undefined}
        title={split ? <><span className="sr-only">{askTitle(x, name)}</span><span aria-hidden><MiddleEllipsis name={name} /></span></> : askTitle(x, name)}
        where={split ? undefined : where}
        titleEnd={onOpen && <button type="button" className="ide-iconbtn approval-req__open" onClick={onOpen} aria-label={t('approval-open-agent', { name })} title={t('approval-open-agent', { name })}><Icon name="chevron" className="rtl:rotate-180" /></button>}
        actions={onAnswer && (readFirst
          ? <>
            {onReview && <Button size="sm" variant="primary" aria-label={t('approval-review-for', { name })} onClick={onReview}>{t('attention-review')}</Button>}
            {!sent && <AnswerButton size="sm" {...off} onClick={() => onAnswer(false)}>{t('approval-deny')}</AnswerButton>}
          </>
          : <AnswerButtons approval={x} size="sm" off={off} alwaysNote={alwaysNoteId(x, surface)}
            onDeny={() => onAnswer(false)} onAllow={() => onAnswer(true)} onAlways={() => onAnswer(true, true)} />)}
        foot={x.always && !readFirst ? <AlwaysNote approval={x} surface={surface} /> : undefined}>
        {/* t-4156: how long it waited and how long is left, under the title. */}
        {split ? <WantsLine approval={x} /> : <AskTimes approval={x} as="p" className="approval-req__times" asked />}
        <AskWords approval={x} brief={readFirst} />
        <SaysNothing approval={x} />
        {x.detail && <AskFiles detail={x.detail} />}
        {x.detail && <LeftOut detail={x.detail} />}
        {x.detail && <FullRequest detail={x.detail} />}
        <CutNote approval={x} />
        {/* ADR-0101: "Allow always" only when the request offers it; in the place of Allow (the primary) when it offers nothing else. */}
        {!readFirst && <AlwaysOnly approval={x} className="mt-1" />}
        {onAnswer && guard.stale && <p id={why} className="m-0 text-xs text-muted">{t('fleet-stale-no-answer')}</p>}
        {onAnswer && sent && <p role="status" className="m-0 text-xs text-muted">{t('approval-sent')}</p>}
        {onAnswer && <ApprovalTrustNotice approvalId={x.id} />}
        {x.detail && <AskChoices detail={x.detail} answers={!!onAnswer && !readFirst} />}
      </ApprovalRequest>
    </div>
  );
}

/** The separator before the time and the machine: its space is a no-break space, because the line is a flex row and the plain space at the
 *  start of a flex item is dropped ("8 min ago· Laptop"). */
const SEP = '\u00a0· ';
// t-5391: the side panel card's second line: what the agent wants, the time left (else how long ago it asked), then its machine. The
// time comes before the machine, so a narrow card shortens the machine's name in the middle (whole in the tooltip), never the time left; the time is
// AskTimes' own, its last minute in the needs colour.
function WantsLine({ approval: x }: { approval: ApprovalModel }) {
  const times = useAskTimes(x);
  const wants = askWants(x);
  const machine = x.machineName?.trim() ? visible(x.machineName.trim()) : '';
  // "8 min ago", not "asked 8 min ago": the line already says what it asks, and the short form keeps the time whole at 300 px.
  const time = times.left || (times.waited ? t('time-ago', { time: times.waited }) : '');
  const whole = [wants, time, machine].filter(Boolean).join(' · ');
  // t-10478: where the ask and its time do not fit one line (a Turkish ask in a 300 px card), the time and the machine go to the next
  // line whole, the ask keeps the first; a separator that starts a line is clipped (the line sits one separator to the left, the
  // ask one separator to the right). Where they fit, the machine takes what is left, shortened in the middle, or goes to the next line whole
  // where less than 3rem is left; the time is never cut.
  return (
    <p className="approval-req__wants" title={whole}>
      <span className="approval-req__wants-line">
        <span className="approval-req__wants-what">{wants}</span>
        {(times.left || time) && (
          <span className="approval-req__wants-where approval-req__wants-when">
            <span className="approval-req__wants-sep">{SEP}</span>
            {times.left ? <AskTimes approval={{ expiresAtMs: x.expiresAtMs }} /> : time}
          </span>
        )}
        {machine && <span className="approval-req__wants-where approval-req__wants-machine"><span className="approval-req__wants-sep">{SEP}</span><MiddleEllipsis name={machine} /></span>}
      </span>
    </p>
  );
}

// A guard of its own for a request drawn alone (no surface passed one): its dwell restarts when what it shows changes.
export function useOwnGuard(x: ApprovalModel, agent?: RequestAgent): AnswerGuard {
  return useAnswerGuard([x.id], (status) => JSON.stringify([requestShown(x, agent), status(x.id)]));
}

// The side panel's card for one request. `onOpen` opens the agent that asks (the panel lists no separate row for it). `guard` is the side
// panel's (one dwell for its whole list); a card drawn alone has its own. Every answer but a switch's goes through it. Without `onResolve`
// (a viewer's window, ADR-0106: the hub would refuse the answer) the card is read-only: the whole ask, and no answers.
export function ApprovalCard({ approval, busy, agent, guard, onResolve, onOpen, onReview, twoLines }: {
  approval: ApprovalModel;
  busy?: boolean;
  agent?: RequestAgent;
  guard?: AnswerGuard;
  onResolve?: (approved: boolean, choice?: StartChoice, always?: boolean) => AnswerResult;
  onOpen?: () => void;
  // t-4475: where Review leads for a request this card cannot show whole: the request on Needs you's page (the shell), else the agent.
  onReview?: () => void;
  // t-5391: the side panel's narrow card: the agent on one line, what it wants, where and when on the next.
  twoLines?: boolean;
}) {
  const own = useOwnGuard(approval, agent);
  const g = guard ?? own;
  // ADR-0057 and ADR-0090 Amendment A (redesign PR 5): a request to start an agent, or to let one act without asking, is a short card with
  // Review, which shows everything it asks for before Allow. A start's answers go through this list's guard; a switch keeps its own
  // guards (its dwell and one-click lock: main-window.md), not this list's.
  if (approval.start || approval.skip || approval.skipUnknown) return <ReviewableRequest approval={approval} agent={agent} guard={g} busy={busy} onOpen={onOpen} onResolve={onResolve} />;
  // t-4475 (R6-1, agent-191): Home's rule on this card too. Allow only beside a request read whole here (`decidableInline`); anything
  // else (an edit, whose change is drawn on Needs you's page; a long or structured ask; one that offers only "always") has Review and Deny.
  return <PlainRequest approval={approval} density="card" surface="card" agent={agent} busy={busy} guard={g} onOpen={onOpen}
    readFirst={!decidableInline(approval)} onReview={onReview ?? onOpen} twoLines={twoLines}
    onAnswer={onResolve ? (ok, always) => g.answer(approval.id, () => (always ? onResolve(true, undefined, true) : onResolve(ok))) : undefined} />;
}
