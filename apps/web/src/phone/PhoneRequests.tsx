import { AnswerButton } from '../components/AnswerButton';
import { onRequestRemoval } from '../components/conversationFocus';
import { useContext, useLayoutEffect, useEffect, useRef, useState } from 'react';
import { SkipApproval } from '../components/SkipApproval';
import { approvalName } from '../net/approvalText';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible, type ApprovalModel, type MachineModel } from '../net/view';
import { Icon } from '../components/Icon';
import { AlwaysNote, AlwaysOnly, alwaysNoteId } from '../components/AllowAlways';
import { StartApproval } from '../components/StartApproval';
import { kindOf } from '../components/AgentTile';
import { AskChoices, AskFiles, AskWords, CutNote, FullRequest, LeftOut, SaysNothing } from '../components/ApprovalCard';
import { AnswerButtons, ApprovalRequest, ASK_ICON, askKind, askTitle } from '../components/ApprovalRequest';
import { ApprovalTrustNotice, AskApproval, MachineTrust, TrustHint } from '../components/TrustHint';
import { EditCounts, EditDiffView } from '../components/EditDiffView';
import { editDiff } from '../net/editDiff';
import { AgentAvatar, Button, Callout, Pill } from '../components/kit';
import { ATTENTION_DWELL_MS } from '../net/attention';
import { requestShown, useAnswerGuard, type AnswerGuard } from '../components/useAnswerGuard';
import type { Dock } from './nav';
import { askLine } from '../net/fleet';
import { detailText, readDetail } from '../net/tool';
import { AskTimes } from '../components/AskTimes';
import { type Resolve, machineName } from './PhoneScreen';

// T44 on the phone (#1048 item 4): its list of requests and its bar for what needs you are surfaces like Home's queue and the side panel,
// with the same guard (`useAnswerGuard`) and the window's holds. Allow and Deny do nothing for a short dwell after anything the surface
// shows changed, after the person came back and after the link came back; a request is answered once on every surface (held while it
// goes, "Answer sent" once it went, answerable again after a fresh dwell when it failed); nothing is sent while the link is down. A start
// goes through the same guard; a switch keeps its own guards (its dwell, its one-click lock).
// What a list of request cards draws, for its guard's layout: a change in any of it can move a card or a button.
// `machine`: the machine's name as the card draws it (the agent's, else the request's, else the machine list's).
// `folded`: drawn as one line (an agent's screen while the bar at the bottom holds a request); a fold or an unfold moves the buttons,
// so it is part of what the guard watches and the dwell starts again with it.
// `untrusted` (t-19125): its machine is known not to trust this device and would refuse the answer, so the card offers none.
// `short` (t-4419): a request with something to read, drawn as its ask line until Review unfolds it in place.
export type PhoneAsk = { approval: ApprovalModel; agent?: AgentTileModel; machine: string; docked: boolean; folded?: boolean; short?: boolean; untrusted?: boolean };
const asksShown = (asks: readonly PhoneAsk[], status: (id: string) => string, around: unknown) =>
  JSON.stringify([around, asks.map((a) => [...requestShown(a.approval, a.agent), a.machine, a.docked, !!a.folded, !!a.short, !!a.untrusted, status(a.approval.id)])]);

// One request in the phone's list: the one request component in its row density (redesign PR 13), with the text across the card and the
// buttons under it, each as wide as it can be. The ask is whole: the action as one chip and the agent's full detail, any hidden character
// written out (what you allow is what you see). A plain request the bar answers says so instead of repeating the buttons; a request to start
// an agent and a switch are read whole in their own cards (they carry a folder, a prompt, settings) and never answered from the bar.
// `onFold`: on an agent's screen, a request folds and unfolds in place (visual pass 2026-11, finding 16). Folded it is one line, the ask's
// title and nothing to answer with: Deny and Allow are only ever beside the ask read whole.
// `onRead` (t-4419, the round 4 close audit's gap 3): a short card (`ask.short`) is the ask as one line, with an edit's counts and how long
// it waited, then Review and Deny. Review unfolds it whole in place, and only then is Allow beside it (the dwell restarts on the unfold).
export function PhoneRequest({ ask, guard, onResolve, onOpen, onFold, onRead }: { ask: PhoneAsk; guard: AnswerGuard; onResolve?: Resolve; onOpen?: () => void; onFold?: (folded: boolean) => void; onRead?: () => void }) {
  const { approval: x, agent, machine, docked } = ask;
  useLayoutEffect(() => {
    const request = document.getElementById(`phone-ask-${x.id}`);
    if (request) return () => onRequestRemoval(request);
  }, [x.id]);
  if (ask.folded && onFold) {
    const title = askTitle(x, visible(agent?.name || approvalName(x)));
    return <div id={`phone-ask-${x.id}`} tabIndex={-1} className="phone-fold kit-tone-needs">
      <button type="button" className="phone-fold__btn" aria-expanded={false} onClick={() => onFold(false)}>
        <span aria-hidden className="phone-fold__chip"><Icon name={ASK_ICON[askKind(x)]} className="size-4" /></span>
        <span className="min-w-0 flex-1 truncate">{title}</span>
        <Icon name="chevronDown" className="size-4 flex-none text-muted" />
      </button>
    </div>;
  }
  // No answer from a device the machine refuses: what it needs first stands above the cards.
  const answers = !!onResolve && !ask.untrusted;
  const first = onResolve && ask.untrusted && <p className="phone-card__why m-0" data-trust-first="">{t('phone-trust-first')}</p>;
  const fold = onFold && <button type="button" className="phone-iconbtn phone-req__open" aria-expanded onClick={() => onFold(true)} aria-label={t('phone-ask-fold')} title={t('phone-ask-fold')}><Icon name="chevronDown" className="size-4 rotate-180" /></button>;
  const send = (go: () => unknown) => guard.answer(x.id, go);
  const stale = guard.stale;
  const staleWhy = stale && <p className="phone-card__why m-0">{t('fleet-stale-no-answer')}</p>;
  if (x.start) return <div id={`phone-ask-${x.id}`} tabIndex={-1} className="phone-card phone-card--slab">{fold && <div className="phone-fold__back">{fold}</div>}<StartApproval approval={x} start={x.start} busy={stale || guard.status(x.id) !== 'open'} waiting={!guard.ready()} onResolve={answers ? (ok, choice) => send(() => onResolve(x, ok, choice)) : undefined} />{first}{onResolve && staleWhy}</div>;
  // ADR-0090 Amendment A: a switch to a mode that skips permissions is read in the node's own rendering, never as raw text. Its answer
  // returns how it went, so the window's holds free it again when it failed.
  if (x.skip || x.skipUnknown) return <div id={`phone-ask-${x.id}`} tabIndex={-1} className="phone-card phone-card--slab">{fold && <div className="phone-fold__back">{fold}</div>}<SkipApproval approval={x} busy={stale} onResolve={answers ? (ok) => onResolve(x, ok) : undefined} />{first}{onResolve && staleWhy}</div>;
  const name = agent?.name || approvalName(x);
  const shownName = visible(name);
  const why = `phone-why-${x.id}`;
  const sent = guard.status(x.id) === 'sent';
  const off = { disabled: stale, 'aria-disabled': !guard.canAnswer(x.id) || undefined, 'aria-describedby': stale ? why : undefined };
  // Pure and bounded (EDIT_LINE_LIMIT); after the early returns above, so not a hook.
  const diff = askKind(x) === 'edit' && x.detail ? editDiff(x.detail) : undefined;
  const plan = !diff && x.detail ? readDetail(x.detail).plan : undefined;
  // One inline line, "laptop · asked 8 min ago" (t-4479: as Needs you says it): the separator is text, drawn only when both parts are (t-4419's line had the title's flex gap
  // and a CSS dot after the machine, and a dot after an empty machine).
  const m = machine.trim();
  const where = <span className="phone-req__where">{m && <bdi>{visible(m)}</bdi>}<AskTimes approval={x} className="phone-req__times" lead={m ? ' · ' : undefined} asked /></span>;
  if (ask.short && onRead) {
    return (
      <div id={`phone-ask-${x.id}`} tabIndex={-1} className="phone-req phone-req--short">
        <ApprovalRequest density="row" stacked icon={ASK_ICON[askKind(x)]}
          avatar={<AgentAvatar agentId={agent?.id} accent={agent?.accent || 'var(--agent-slate)'} kind={kindOf({ kind: agent?.kind, name })} size="s" />}
          title={askTitle(x, shownName)} where={where}
          actions={<>
            <Button variant="primary" aria-expanded={false} aria-controls={`phone-ask-${x.id}`} onClick={onRead}>{t('attention-review')}</Button>
            {answers && !docked && !sent && <AnswerButton {...off} aria-label={t('fleet-deny-for', { name: shownName })} onClick={() => send(() => onResolve(x, false))}>{t('approval-deny')}</AnswerButton>}
          </>}
          foot={onResolve && (stale || sent || first) ? <>
            {first}
            {stale && <p id={why} className="phone-card__why m-0">{t('fleet-stale-no-answer')}</p>}
            {sent && <p role="status" className="phone-card__why m-0">{t('approval-sent')}</p>}
          </> : undefined}>
          <p className="approval-req__what phone-req__line" data-ask-line="">
            <span className="approval-req__cmd" dir="auto">{visible(x.detail ? `${x.action} · ${detailText(x.detail)}` : x.action)}</span>
            {diff && <EditCounts diff={diff} />}
          </p>
        </ApprovalRequest>
      </div>
    );
  }
  return (
    <div id={`phone-ask-${x.id}`} tabIndex={-1} className="phone-req">
      <ApprovalRequest density="row" stacked icon={ASK_ICON[askKind(x)]}
        avatar={<AgentAvatar agentId={agent?.id} accent={agent?.accent || 'var(--agent-slate)'} kind={kindOf({ kind: agent?.kind, name })} size="s" />}
        title={askTitle(x, shownName)} where={where}
        titleEnd={fold || onOpen && <button type="button" className="phone-iconbtn phone-req__open" onClick={onOpen} aria-label={t('approval-open-agent', { name: shownName })} title={t('approval-open-agent', { name: shownName })}><Icon name="chevron" className="size-4 rtl:rotate-180" /></button>}
        actions={answers && !docked && <AnswerButtons approval={x} off={off} alwaysNote={alwaysNoteId(x, 'phone')}
          onDeny={() => send(() => onResolve(x, false))} onAllow={() => send(() => onResolve(x, true))} onAlways={() => send(() => onResolve(x, true, undefined, true))} />}
        foot={onResolve && (docked || x.always || stale || sent || first) ? <>
          {first}
          {docked && <p className="phone-card__why m-0">{t('phone-answer-below')}</p>}
          {answers && !docked && x.always && <AlwaysNote approval={x} surface="phone" />}
          {/* A docked card's reason is the bar's, beside its disabled buttons. */}
          {stale && !docked && <p id={why} className="phone-card__why m-0">{t('fleet-stale-no-answer')}</p>}
          {sent && <p role="status" className="phone-card__why m-0">{t('approval-sent')}</p>}
        </> : undefined}>
        {plan ? <AskWords approval={x} /> : <p className="approval-req__what"><span className="approval-req__cmd" dir="auto">{visible(x.action)}</span></p>}
        {/* t-4362 (a)'s follow-up: an edit whose input reads whole as a known shape is drawn as its lines, as Needs you's frame does
            (`editDiff` of the request's own input only), with the input as it came one tap away; anything else is the input as it came. */}
        {diff ? <>
          <EditDiffView diff={diff} />
          <details className="phone-card__full"><summary>{t('approval-full-request')}</summary><pre className="phone-card__detail">{visible(x.detail)}</pre></details>
        </> : plan ? <><LeftOut detail={x.detail} /><FullRequest detail={x.detail} /></>
          : x.detail && <pre className="phone-card__detail">{visible(x.detail)}</pre>}
        <CutNote approval={x} />
        <SaysNothing approval={x} />
        {x.detail && !diff && <AskFiles detail={x.detail} />}
        {x.detail && !diff && <AskChoices detail={x.detail} answers={answers} />}
        {/* ADR-0101: "Allow always" only when the request offers it; in the place of Allow (the primary) when it offers nothing else. */}
        {!docked && !ask.untrusted && <AlwaysOnly approval={x} className="mt-1" />}
        {answers && <ApprovalTrustNotice approvalId={x.id} />}
      </ApprovalRequest>
    </div>
  );
}

// The phone's request cards for one screen, under one guard (one dwell for the list, the window's holds). `around`: whatever above the
// cards can move them (a notice, the trust callout, the link row), so a change there restarts the dwell too.
export function useAskGuard(asks: readonly PhoneAsk[], stale: boolean, around: unknown): AnswerGuard {
  return useAnswerGuard(asks.map((a) => a.approval.id), (status) => asksShown(asks, status, around), stale);
}

// The machines that have said they do not trust this device, among those that ask (ADR-0061), named once at the top of the list instead
// of on every card; the machine still decides either way.
export function TrustCallout({ machines, nodes }: { machines: readonly string[]; nodes: readonly string[] }) {
  const hintOf = useContext(MachineTrust);
  if (machines.length === 0) return null;
  // One ask goes to every other device of this person, so one button serves all the machines; a single machine also says its command.
  const hints = nodes.flatMap((n) => hintOf?.(n) ?? []);
  const hint = hints.length === 1 ? hints[0] : undefined;
  const askApproval = hints.find((h) => h.askApproval)?.askApproval;
  const list = new Intl.ListFormat(document.documentElement.lang || undefined, { type: 'conjunction' }).format(machines.map(visible));
  return (
    <Callout tone="info" icon="lock" title={t('phone-untrusted-title')}>
      <p className="m-0">{t('phone-untrusted-machines', { machines: list, count: machines.length })}</p>
      {hint ? <div className="mt-2 grid gap-2"><TrustHint {...hint} variant="first" /></div> : askApproval && <div className="mt-2"><AskApproval ask={askApproval} answers /></div>}
      {/* t-5395: one button across the card, as the request cards' answers below it, not a small box beside them. */}
      <a className="kit-btn mt-2 w-full justify-center" href="#/device">{t('device-link')}</a>
    </Callout>
  );
}

/** The bar's place for the answers when the machine would refuse them: why, and the way to be trusted there. */
function TrustFirst({ node, machine }: { node: string; machine: string }) {
  const hint = useContext(MachineTrust)?.(node);
  return <div className="mt-2 grid gap-2" data-trust-first="">
    <p className="m-0">{t('phone-untrusted-machines', { machines: visible(machine || node), count: 1 })}</p>
    {hint && <TrustHint {...hint} variant="first" />}
    {!hint?.askApproval && <a className="kit-btn w-full justify-center" href="#/device">{t('device-link')}</a>}
  </div>;
}

const bring = (id: string) => document.getElementById(id)?.scrollIntoView?.({ block: 'center', behavior: 'smooth' });

// How long a newly shown request keeps Allow and Deny off: the window's one dwell (T44), as every other surface.
export const DOCK_DWELL_MS = ATTENTION_DWELL_MS;

// What needs you, reachable with one thumb at the bottom of the screen (above the bar on the list). A plain yes or no that is short
// enough to be read whole here (the fleet console's rule, `decidableInline`) has Deny and Allow; anything else has one button that brings
// its full card into view or opens the agent that asks. The bar is a surface of its own under the shared guard (its dwell restarts with
// anything it shows, its answers are held with the window), and it answers one request at a time: while its answer goes, the next request
// it shows waits for it. Off with its reason while the link is down; the same signing answers.
// `untrusted` (t-19125): the machine would refuse an answer from here, so what it needs first stands where the answers would.
// `brief` (t-19410): the person writes with the keyboard open, so only the bar's line is drawn, a button that brings the request back. The
// card is not there at all: nothing of it can be pressed, and it comes back from its top.
export function NeedsDock({ dock, count, machines, stale, brief = false, untrusted, onResolve, onOpen }: { dock: Dock; count: number; brief?: boolean; machines: readonly MachineModel[]; stale: boolean; untrusted?: (node: string) => boolean; onResolve?: Resolve; onOpen: (id: string) => void }) {
  const x = dock.kind === 'answer' ? dock.approval : undefined;
  const id = x?.id;
  const who = dock.kind === 'answer' || dock.kind === 'review' ? (dock.agent?.name ?? approvalName(dock.approval)) : dock.kind === 'agent' ? dock.agent.name : t('pair-section', { count: dock.count });
  const where = dock.kind === 'answer' || dock.kind === 'review' ? (dock.agent?.machine || machineName(machines, dock.approval.node)) : dock.kind === 'agent' ? dock.agent.machine : '';
  const line = dock.kind === 'answer' ? askLine(dock.approval.action, dock.approval.detail) : '';
  const refused = !!onResolve && !!x && !!untrusted?.(x.node);
  const guard = useAnswerGuard(id ? [id] : [], (status) => JSON.stringify([dock.kind, brief, id ?? '', who, where, line, refused, id ? status(id) : '']), stale);
  // One at a time: set at once by the press that sent (a ref, so two presses in one batch see it), cleared when that answer settles.
  const going = useRef(false);
  const [busy, setBusy] = useState(false);
  const answer = (ok: boolean) => {
    if (!x || !onResolve || refused || going.current) return;
    guard.answer(x.id, () => {
      going.current = true;
      setBusy(true);
      const done = () => { going.current = false; setBusy(false); };
      let r: unknown;
      try { r = onResolve(x, ok); } catch (e) { done(); throw e; }
      Promise.resolve(r).then(done, done);
      return r;
    });
  };
  // A new request is announced politely (not as an alert) and takes nothing from where the user is; but a focus that was on a button
  // of the request that went moves to the bar instead of falling to the page.
  const box = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const dock = box.current;
    if (dock) return () => onRequestRemoval(dock);
  }, []);
  const had = useRef(false);
  const first = useRef(true);
  useEffect(() => {
    if (first.current) { first.current = false; return; }
    if (had.current) box.current?.focus();
  }, [id, dock.kind]);
  const why = 'phone-dock-why';
  const sent = !!id && guard.status(id) === 'sent';
  const says = [t('phone-needs', { count }),
    dock.kind === 'answer' || dock.kind === 'review' ? askTitle(dock.approval, visible(who)) : visible(who),
    dock.kind === 'answer' && visible(line), visible(where),
    dock.kind === 'answer' && (!onResolve ? t('approval-watching') : refused ? t('phone-untrusted-machines', { machines: visible(where || dock.approval.node), count: 1 }) : stale ? t('fleet-stale-no-answer') : sent && t('approval-sent')),
  ].filter(Boolean).join(' · ');
  const avatar = dock.kind === 'answer' && <AgentAvatar agentId={dock.agent?.id} accent={dock.agent?.accent || 'var(--agent-slate)'} kind={kindOf({ kind: dock.agent?.kind, name: who })} size="s" />;
  const off = { disabled: stale || !onResolve, 'aria-disabled': busy || !(id && guard.canAnswer(id)) || undefined, 'aria-describedby': stale ? why : undefined };
  return (
    <section ref={box} tabIndex={-1} className="phone-dock" data-brief={brief || undefined} aria-label={t('phone-needs', { count })}
      onFocus={() => { had.current = true; }} onBlur={(e) => {
        // Switching windows keeps the active element. Clicking empty space leaves the bar.
        if (!e.currentTarget.contains(document.activeElement)) had.current = e.currentTarget.contains(e.relatedTarget as Node | null);
      }}>
      {/* What is announced is in words of its own: the time left changes each second at the end, and inside a live region every change
          would read the whole bar again. */}
      <p role="status" aria-live="polite" aria-atomic="true" className="sr-only" data-dock-says="">{says}</p>
      {brief && <button type="button" className="phone-dock__brief" data-dock-brief=""
        aria-label={[t('phone-needs', { count }), (dock.kind === 'answer' || dock.kind === 'review') && t('approval-review-for', { name: visible(who) })].filter(Boolean).join(' · ')}
        onClick={() => {
          // Leaving the field brings the request back (useWriting). Not every phone's browser leaves it for a press on a button.
          (document.activeElement as HTMLElement | null)?.blur();
          box.current?.focus({ preventScroll: true });
        }}>
        <span className="phone-dock__title">{t('attention-title')}<Pill tone="needs">{count}</Pill></span>
        <Icon name="chevron" className="size-4 -rotate-90" />
      </button>}
      {!brief && <><div className="phone-dock__head">
        <span className="phone-dock__title">{t('attention-title')}<Pill tone="needs"><span className="sr-only">· </span>{count}</Pill></span>
        {/* Where the letters leave the title no room beside them, the two signs of the request stand here (t-19310). */}
        {dock.kind === 'answer' && <span aria-hidden className="phone-dock__signs"><span className="kit-chip kit-tone-needs"><Icon name={ASK_ICON[askKind(dock.approval)]} /></span>{avatar}</span>}
        {/* The request the bar answers says who and where in its own card; anything else says it here. */}
        {dock.kind !== 'answer' && <span className="min-w-0 flex-1 truncate text-caption text-muted">{dock.kind === 'review' ? <>{visible(where)}<AskTimes approval={dock.approval} lead={where ? ' · ' : undefined} asked /></> : <>{visible(who)}{where ? ` · ${visible(where)}` : ''}</>}</span>}
      </div>
      {/* t-19125: what it asks stands here once; the card above opens from Review and holds it whole. */}
      {dock.kind === 'review' && <p className="m-0 font-semibold break-words" data-dock-ask="">{askTitle(dock.approval, visible(who))}</p>}
      {/* The one request component in its row density, stacked (redesign PR 13): the ask whole, then Deny and Allow, 52 px. */}
      {dock.kind === 'answer' && <ApprovalRequest density="row" stacked className="phone-dock__req" icon={ASK_ICON[askKind(dock.approval)]}
        avatar={avatar}
        title={askTitle(dock.approval, visible(who))} where={<span className="phone-req__where">{/* Refused, the line under it names the machine; on a small phone its button needs this room. */}{where && !refused && <bdi>{visible(where)}</bdi>}<AskTimes approval={dock.approval} className="phone-req__times" lead={where && !refused ? ' · ' : undefined} asked /></span>}
        actions={onResolve && !refused && <AnswerButtons approval={dock.approval} off={off} onDeny={() => answer(false)} onAllow={() => answer(true)} />}
        foot={!onResolve
          // ADR-0106: a viewer's bar shows the request with no answers (the hub would refuse them), and says why.
          ? <p className="phone-card__why m-0" data-watching>{t('approval-watching')}</p>
          : stale || sent ? <>
            {stale && <p id={why} className="phone-card__why m-0">{t('fleet-stale-no-answer')}</p>}
            {sent && <p className="phone-card__why m-0">{t('approval-sent')}</p>}
          </> : undefined}>
        <p className="approval-req__what"><span className="approval-req__cmd" dir="auto">{visible(line)}</span></p>
        {onResolve && !refused && <ApprovalTrustNotice approvalId={dock.approval.id} />}
        {refused && <TrustFirst node={dock.approval.node} machine={where} />}
      </ApprovalRequest>}
      {dock.kind === 'review' && <Button className="phone-dock__btn" onClick={() => (dock.agent ? onOpen(dock.agent.id) : bring(`phone-ask-${dock.approval.id}`))}>{t('fleet-review')}</Button>}
      {dock.kind === 'agent' && <Button className="phone-dock__btn" onClick={() => onOpen(dock.agent.id)}>{t('action-open')}</Button>}
      {dock.kind === 'pair' && <Button className="phone-dock__btn" onClick={() => bring('phone-pair')}>{t('fleet-review')}</Button>}</>}
    </section>
  );
}
