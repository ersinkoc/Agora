import { MachineKinds } from '../app/useKnownKinds';
import { AnswerButton } from './AnswerButton';
import { Fragment, useContext, useEffect, useId, useMemo, useState, type ReactNode } from 'react';
import { foldProjectId } from '../terminal/typingGrant';
import { CloseConfirm } from './CloseAgent';
import { shownKey, useKeymap } from '../keys/view';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { leaderFirst } from '../net/team';
import { useAgentRoles } from './useAgentRole';
import { workingCounts, type AttentionItem, type FleetFilter, FLEET_FILTERS, matchesModelPick, modelPicks, projectSpread, sharedAcross, homeGroups, type ProjectSpread, type FleetCounts, collapseAttention, decidableInline, emptyKind, fleetView, groupFleet, type AttentionRow } from '../net/fleet';
import { saveGroupBy, useGroupBy } from '../net/fleetPrefs';
import { PublicNames, viaWayIn } from '../net/wayIn';
import { GroupByControl, groupTitle } from './GroupByControl';
import { ProjectChip, ProjectHint } from './ProjectMark';
import { ago, agoShort } from '../net/time';
import { editDiff } from '../net/editDiff';
import { EditCounts } from './EditDiffView';
import type { UsageSummary } from '../net/usage';
import { approvalName } from '../net/approvalText';
import { detailText } from '../net/tool';
import { diskAlerts, type ApprovalModel, type MachineModel, visible } from '../net/view';
import { DiskAlertsBlock, DiskAlertsLine } from './MachineGauges';
import { AgentTile, kindOf } from './AgentTile';
import { ModelPick } from './ModelPick';
import { Skeleton } from './EmptyState';
import { Icon, type IconName } from './Icon';
import { AgentAvatar, Button, CopyChip, Pill, StatTile, stateTone } from './kit';
import { AnswerButtons, ApprovalRequest, ASK_ICON, askKind, askTitle } from './ApprovalRequest';
import { Mark } from './StateBadge';
import { ReviewDialog } from './ReviewRequest';
import { ShareHolds, useAnswerGuard } from './useAnswerGuard';
import type { StartChoice } from './StartApproval';
import { PairRecentList, PairWindowControl, type PairingUi } from './Pairing';
import { PairRequest } from './PairRequest';
import { isolated, peerText } from './pairChoice';
import { AgentNumber } from './AgentNumber';
import { agentNumberLabels, type AgentNumberLabel } from '../net/agentNumber';

export const ATTENTION_SHOWN = 6;

// The queue's rows on the page now: the shell's Home shows the first only (the rest is one link away), else the first few or, opened, all.
export function shownRows<R>(rows: readonly R[], onMore: boolean, all: boolean): readonly R[] {
  return onMore ? rows.slice(0, 1) : all ? rows : rows.slice(0, ATTENTION_SHOWN);
}

// t-5391 (UI round 9, C): the agents whose request a card on the page already says (its own card, or a "same ask" card for several), so
// their tiles say only their state instead of saying it again.
export function cardedAgents(rows: readonly AttentionRow[]): ReadonlySet<string> {
  const ids = new Set<string>();
  for (const row of rows) {
    for (const it of row.kind === 'one' ? [row.item] : row.items) {
      if (it.kind === 'approval') ids.add(it.approval.agentId);
    }
  }
  return ids;
}

export type LinkState = 'connecting' | 'live' | 'offline';

// What one filter chip says, in the state words the rest of the window uses.
/** How many a group of Home holds; of Working only those known to work, with those of an away machine said beside it (F518767). */
function GroupCount({ group: g }: { group: { key: string; agents: AgentTileModel[] } }) {
  const n = g.key === 'working' ? workingCounts(g.agents) : { working: g.agents.length, away: 0 };
  return <>
    {n.working > 0 && <span className="fleet-home-group__count">{n.working}</span>}
    {n.away > 0 && <span className="fleet-home-group__away" data-working-away="">{t('count-away', { count: n.away })}</span>}
  </>;
}

const FILTER_WORD: Record<FleetFilter, string> = { 'needs-you': 'state-needs-you', working: 'state-working', finished: 'state-finished', failed: 'fleet-failed' };
const countOf = (c: FleetCounts, f: FleetFilter): number => (f === 'needs-you' ? c.needs : c[f]);

// The header: five answers, each a live count, as stat tiles (only Needs you is tinted, and only above zero). Four are filters of the tiles
// below (a press shows only those, a second press shows everything again); the machines count opens the machines page. A count of zero is
// quiet and not pressable, unless it is the filter in use (then it can still be turned off).
export function FleetSummary({ counts, filter, onFilter }: { counts: FleetCounts; filter?: FleetFilter; onFilter?: (f: FleetFilter | undefined) => void }) {
  const machines = counts.machinesTotal === 0 ? t('machines-online', { count: 0 }) : t('fleet-machines', { online: counts.machinesOnline, total: counts.machinesTotal });
  return (
    <div className="fleet-summary" role="group" aria-label={t('fleet-summary-label')}>
      {FLEET_FILTERS.map((f) => {
        const n = countOf(counts, f);
        const on = filter === f;
        const press = onFilter && (n > 0 || on) ? () => onFilter(on ? undefined : f) : undefined;
        // The mark's shape beside the word; the word is the name (the mark adds nothing for a screen reader).
        const mark = <span className={`kit-mark kit-tone-${f === 'failed' ? 'danger' : stateTone(f)}`}><Mark state={f === 'failed' ? 'finished' : f} failed={f === 'failed'} /></span>;
        return <StatTile key={f} value={n} label={t(FILTER_WORD[f])} mark={mark} tone={f === 'needs-you' ? 'needs' : undefined} pressed={on} onPress={press}
          title={press ? `${t('fleet-filter-hint')}: ${t(FILTER_WORD[f])}` : undefined} />;
      })}
      <a className={`kit-stat fleet-stat--machines${counts.machinesOnline === 0 ? ' kit-stat--zero' : ''}`} href="#/machines" aria-label={machines} title={machines}>
        <span className="kit-stat__n">{counts.machinesOnline}</span>
        <span className="kit-stat__label"><Icon name="machine" className="size-3.5" />{t('fleet-stat-machines', { total: counts.machinesTotal })}</span>
      </a>
    </div>
  );
}

// The one line of what an agent asks: the request's own words, short. Anything long goes through the full card. A start request's title
// already says it wants to start another agent, so its line is the start of its first prompt (cut: it is only ever reviewed, never answered
// here).
function askText(x: ApprovalModel): string {
  // A switch to act without asking: what it would mean, in the window's words (the title names it; the ids are read in its full card).
  if (x.skip) return t('skip-approval-body');
  if (x.start) return x.start.prompt.trim() ? visible(x.start.prompt.replace(/\s+/g, ' ').trim()) : t('start-approval-no-prompt');
  const d = x.detail ? detailText(x.detail) : '';
  return visible(d ? `${x.action} · ${d}` : x.action);
}

// A start or a switch to act without asking is read and answered in Review (#1070); a switch the window cannot read keeps its full card.
const reviewsHere = (x: ApprovalModel): boolean => !!(x.start || x.skip);

const askOf = (it: AttentionItem): string => (it.kind === 'approval' ? askText(it.approval) : it.kind === 'pair' ? t('pair-row-what') : t('fleet-waiting-in-terminal'));

// The icon chip of a request card: what kind of thing is asked.
function iconOf(it: AttentionItem): IconName {
  if (it.kind === 'pair') return 'machine';
  if (it.kind === 'agent') return 'terminal';
  return ASK_ICON[askKind(it.approval)];
}

// What one agent's card shows, worked out once: the card is drawn from it and the dwell's identity is made of it, so nothing on the card
// can change without the dwell starting again (Codex review of #1028).
interface RowModel {
  name: string;
  title: string; // the ask itself ("codex · teal wants to run a command"), or the agent's name when it waits in its terminal
  icon: IconName;
  machine?: string;
  project?: string;
  ask: string;
  inline: boolean; // Allow and Deny are on the card
  when?: string; // "Asked 3 minutes ago", when the queue shows it (drawn in a box of its own width: not part of the dwell's identity)
  action: 'answer' | 'review' | 'agent' | 'panel' | 'none';
  agentId?: string;
}

// The queue: everything that needs the user, most urgent first, one request card each (the kit's Callout, amber, never a bar on one side).
// A plain yes or no has Allow and Deny in its card (the same answer, signed the same way, as the banner above the terminal); anything with
// something to read opens the agent, where the whole request is. A start or a switch (#1070) opens Review here, over Home: the same dialog
// the agent's card opens, so it takes one Review wherever it is seen.
export function AttentionQueue({ items, machines, now, onOpen, onResolve, onReview, stale, pairing, numbers: given, onMore, review, all: shownAll, onAll }: {
  items: readonly AttentionItem[];
  machines: readonly MachineModel[];
  now: number;
  onOpen: (agentId: string) => void;
  // What it returns says how the answer went: `false` (or a promise of it, or one that rejects) is a failed answer.
  onResolve?: (a: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => void | boolean | PromiseLike<void | boolean>;
  // Where a request is read in full when this window does not list its agent (so there is no agent to open).
  onReview?: () => void;
  // The link is not live: an answer cannot be signed to a machine through it, so Allow and Deny wait, with the reason shown.
  stale?: boolean;
  // ADR-0065: answers a machine's request to join, in the full card the row opens.
  pairing?: PairingUi;
  // t-2346: the agents' numbers, worked out over everything shown with the queue (else over the queue's own agents).
  numbers?: ReadonlyMap<string, AgentNumberLabel>;
  // t-3703 (ADR-0024 Amendment A): the shell's Home shows the first request only, and the rest is one link to the Needs you place.
  onMore?: () => void;
  // t-4358: the window shell's Home offers Review (the agent, where the whole request is) beside Deny and Allow, as the frame does.
  review?: boolean;
  // t-5391: whether every row is shown, when the page that draws the queue keeps it (Home: its tiles must know which asks a card says).
  all?: boolean;
  onAll?: (all: boolean) => void;
}) {
  const own = useMemo(() => (given ? undefined : agentNumberLabels(items.flatMap((it) => (it.kind !== 'pair' && it.agent ? [it.agent] : [])))), [given, items]);
  const numbers = given ?? own ?? new Map<string, AgentNumberLabel>();
  const machineName = (id: string) => machines.find((m) => m.id === id)?.name;
  // The key of "Next that needs me" as it is now (N unless the person changed it; none, no hint).
  const nextKey = shownKey(useKeymap(), 'attention.next');
  // A glance is a few rows: the most urgent ones, and the rest one press away. Many identical asks are one row.
  const [ownAll, setOwnAll] = useState(false);
  const all = shownAll ?? ownAll;
  const setAll = onAll ?? setOwnAll;
  const [each, setEach] = useState<ReadonlySet<string>>(new Set());
  const rows = useMemo(() => collapseAttention(items), [items]);
  const shown = shownRows(rows, !!onMore, all);
  // How long it has waited is shown on every row or on none: a list where some rows say it and others do not reads as if those were fresh.
  const knownWait = items.length > 0 && items.every((x) => x.kind !== 'pair' && !!x.sinceMs);
  const toggleEach = (key: string) => setEach((cur) => { const next = new Set(cur); if (!next.delete(key)) next.add(key); return next; });

  // A request to join is a row with one button, Review: its full card (name, system, address, number, Approve) opens under the row. It
  // never has Approve in the row, because the owner must see the number first.
  const [read, setRead] = useState<ReadonlySet<string>>(new Set());
  const toggleRead = (key: string) => setRead((cur) => { const next = new Set(cur); if (!next.delete(key)) next.add(key); return next; });

  // #1070: the start or switch whose Review is open over Home, by request id. It is drawn from the list as it is now, so a request that
  // leaves the list takes the dialog with it.
  const [reviewing, setReviewing] = useState<string | undefined>();
  const reviewed = reviewing === undefined ? undefined
    : items.find((it): it is Extract<AttentionItem, { kind: 'approval' }> => it.kind === 'approval' && it.approval.id === reviewing && reviewsHere(it.approval));
  // Gone from the list: forgotten, so the same request asked again later does not open Review by itself.
  useEffect(() => { if (reviewing !== undefined && !reviewed) setReviewing(undefined); }, [reviewing, reviewed]);

  // T44 (`useAnswerGuard`, shared with the side panel and the cards above a terminal and a composer): Allow and Deny in a card do nothing
  // for a short dwell after anything on the list changed, after the person came back to the window and after the link came back, and a
  // request is answered once. The layout is made of the model of every agent card on screen, opened "Review each" lists included (the
  // cards are drawn from these same models), and of each card's status, so an answer settling restarts the dwell.
  const model = (it: Exclude<AttentionItem, { kind: 'pair' }>, inlineOk: boolean): RowModel => {
    const agent = it.agent;
    const name = visible(it.kind === 'approval' ? (agent?.name || approvalName(it.approval)) : it.agent.name);
    const inline = inlineOk && it.kind === 'approval' && !!onResolve && decidableInline(it.approval);
    const review = !inline && it.kind === 'approval' && reviewsHere(it.approval);
    return {
      name,
      title: it.kind === 'approval' ? askTitle(it.approval, name) : name,
      icon: iconOf(it),
      machine: visible(agent?.machine || (it.kind === 'approval' ? it.approval.machineName || machineName(it.approval.node) || '' : '')) || undefined,
      project: agent ? visible(agent.project || agent.workspace) : undefined,
      ask: askOf(it),
      inline,
      // t-4479: as Needs you says it, "asked 8 min ago".
      when: knownWait && it.sinceMs ? t('needs-asked-ago', { time: agoShort(it.sinceMs, now) }) : undefined,
      action: inline ? 'answer' : review ? 'review' : agent ? 'agent' : onReview ? 'panel' : 'none',
      agentId: agent?.id,
    };
  };
  const guard = useAnswerGuard(items.flatMap((it) => (it.kind === 'approval' ? [it.approval.id] : [])), (statusOf) => {
    const identity = (it: AttentionItem, inlineOk: boolean): string => (it.kind === 'pair'
      ? JSON.stringify([it.key, peerText(it.card.name), read.has(it.key)])
      : JSON.stringify([it.key, it.kind === 'approval' ? [it.approval.action, it.approval.detail, statusOf(it.approval.id)] : '', { ...model(it, inlineOk), when: !!model(it, inlineOk).when }]));
    // Review opening or closing over Home starts the dwell again: a second click on its Close never lands on an Allow in a row under it.
    return JSON.stringify([all, stale, reviewing ?? null, shown.map((r) => (r.kind === 'one' ? identity(r.item, true)
      : [r.key, r.items.length, r.agentKind, r.machine, askOf(r.items[0] as AttentionItem), each.has(r.key) ? r.items.map((it) => identity(it, false)) : null]))]);
  }, stale);
  const { canAnswer } = guard;
  const sentTo = (id: string) => guard.status(id) === 'sent';
  const answer = (a: ApprovalModel, ok: boolean) => guard.answer(a.id, () => onResolve?.(a, ok));

  // With a side panel (Review opens it, where the full card is) the card is brought into view there; without one it opens under its row.
  const reviewPair = (key: string, id: string) => {
    if (onReview) {
      onReview();
      if (typeof requestAnimationFrame === 'function') requestAnimationFrame(() => { const el = document.getElementById(`pair-request-${id}`); el?.scrollIntoView?.({ block: 'nearest' }); el?.focus(); });
      return;
    }
    toggleRead(key);
  };
  // Every card of the queue is the one request component in its row density (redesign PR 4).
  const card = (key: string, cls: string, icon: IconName, title: ReactNode, body: ReactNode, actions: ReactNode, avatar?: ReactNode, where?: ReactNode) => (
    <li key={key} className={cls}><ApprovalRequest density="row" icon={icon} avatar={avatar} title={title} where={where} actions={actions}>{body}</ApprovalRequest></li>
  );
  const pairRow = (it: Extract<AttentionItem, { kind: 'pair' }>) => {
    const open = read.has(it.key);
    const c = it.card;
    return card(it.key, `fleet-ask${open ? ' fleet-ask--open' : ''}`, 'machine',
      <bdi className="fleet-ask__name">{peerText(c.name)}</bdi>,
      <>
        <p className="fleet-ask__what">{t('pair-row-what')}</p>
        {open && pairing && <div id={`pair-row-${c.id}`} className="mt-2"><PairRequest inline guard={guard} request={c} offline={pairing.offline} trust={pairing.canTrust} onAnswer={(a, r, tr) => pairing.onAnswer(c, a, r, tr)} /></div>}
      </>,
      <Button size="sm" variant="primary" aria-expanded={onReview ? undefined : open} aria-controls={onReview ? `pair-request-${c.id}` : `pair-row-${c.id}`} aria-label={t('pair-review-for', { name: isolated(c.name) })} onClick={() => reviewPair(it.key, c.id)}>{open && !onReview ? t('pair-hide') : t('fleet-review')}</Button>,
      undefined, <span className="fleet-ask__where">{t('pair-row-where')}</span>);
  };
  const rowOf = (it: AttentionItem, inlineOk: boolean) => {
    if (it.kind === 'pair') return pairRow(it);
    const agent = it.agent;
    const { name, title, icon, machine, project, ask, inline, when, action, agentId } = model(it, inlineOk);
    // t-4479: an edit's size on its ask line, as the phone and Needs you give it. Pure and bounded (EDIT_LINE_LIMIT).
    const counts = it.kind === 'approval' && askKind(it.approval) === 'edit' && it.approval.detail ? editDiff(it.approval.detail) : undefined;
    const where = [machine, project].filter(Boolean).join(' · ');
    const why = `fleet-stale-why-${it.key}`;
    const off = { 'aria-disabled': !(it.kind === 'approval' && canAnswer(it.approval.id)) || undefined, disabled: stale, 'aria-describedby': stale ? why : undefined };
    return card(it.key, 'fleet-ask', icon,
      <><bdi className="fleet-ask__name">{title}</bdi>{agent && <AgentNumber label={numbers.get(agent.id)} className="ms-1.5" />}</>,
      <>
        {/* A request that can be answered here is shown whole, never cut; the others may be cut because they are read in the full card. */}
        <p className={`fleet-ask__what${inline ? '' : ' fleet-ask__what--clamp'}`} title={ask}>{inline ? <span className="fleet-ask__cmd" dir="auto">{ask}</span> : ask}{counts && <> <EditCounts diff={counts} /></>}</p>
        {inline && stale && <span id={why} className="fleet-ask__why">{t('fleet-stale-no-answer')}</span>}
        {it.kind === 'approval' && sentTo(it.approval.id) && <span role="status" className="fleet-ask__why">{t('attention-sent')}</span>}
      </>,
      // "Always" is never answered from a row (ADR-0101: `decidableInline` sends a request that offers only that to its full card).
      action === 'answer' && it.kind === 'approval' ? <>
        {review && agentId && !sentTo(it.approval.id) && <Button size="sm" aria-label={t('fleet-review-for', { name })} onClick={() => onOpen(agentId)}>{t('attention-review')}</Button>}
        <AnswerButtons approval={it.approval} size="sm" off={off} denyLabel={t('fleet-deny-for', { name })} allowLabel={t('fleet-allow-for', { name })}
          onDeny={() => answer(it.approval, false)} onAllow={() => answer(it.approval, true)} />
        {sentTo(it.approval.id) && agentId && <Button size="sm" aria-label={t('fleet-review-for', { name })} onClick={() => onOpen(agentId)}>{t('attention-review')}</Button>}
      </> : review && it.kind === 'approval' && !reviewsHere(it.approval) && (action === 'agent' || action === 'panel') ? <>
        {/* t-4419 (R5-2): a request with something to read is read where it is whole (its agent, or Needs you), so Allow is only there;
            Deny asks no reading and stays on the card, under the same dwell and guards as the card's other answers. */}
        <Button size="sm" variant="primary" aria-label={t('fleet-review-for', { name })} onClick={() => (agentId && action === 'agent' ? onOpen(agentId) : onReview?.())}>{t('attention-review')}</Button>
        {onResolve && !sentTo(it.approval.id) && <AnswerButton size="sm" {...off} aria-label={t('fleet-deny-for', { name })} onClick={() => answer(it.approval, false)}>{t('approval-deny')}</AnswerButton>}
      </> : action === 'review' && it.kind === 'approval' ? <Button size="sm" variant="primary" aria-haspopup="dialog" aria-label={t('fleet-review-for', { name })} onClick={() => setReviewing(it.approval.id)}>{t('fleet-review')}</Button>
        : action === 'agent' && agentId ? <Button size="sm" variant="primary" aria-label={t(it.kind === 'approval' ? 'fleet-review-for' : 'fleet-open-for', { name })} onClick={() => onOpen(agentId)}>{t(it.kind === 'approval' ? 'fleet-review' : 'action-open')}</Button>
        : action === 'panel' && onReview ? <Button size="sm" variant="primary" aria-label={t('fleet-review-for', { name })} onClick={onReview}>{t('fleet-review')}</Button> : null,
      <AgentAvatar agentId={agent?.id} accent={agent?.accent ?? 'var(--agent-slate)'} kind={kindOf({ kind: agent?.kind, name })} size="s" />,
      <>
        {/* One line, "laptop · login-fix · asked 8 min ago": the separator is text, drawn only when both parts are. */}
        <span className="fleet-ask__where">{where}{where && when && it.sinceMs ? ' · ' : ''}{when && it.sinceMs ? <time className="fleet-ask__time" dateTime={new Date(it.sinceMs).toISOString()}>{when}</time> : null}</span>
      </>);
  };

  return (
    <section className="fleet-attention" aria-labelledby="fleet-attention-h">
      {/* t-4419 (R5-2): the shell's Home draws nothing over its request; the heading stays for the section's name, read aloud only. */}
      <div className={review ? 'sr-only' : 'fleet-section__head'}>
        <h2 id="fleet-attention-h" className="fleet-section__title">{t('attention-title')}{items.length > 0 && <Pill tone="needs"><span className="sr-only">· </span>{items.length}</Pill>}</h2>
        {items.length > 0 && nextKey && !review && <span className="fleet-hint"><kbd className="ide-kbd">{nextKey}</kbd> {t('ide-welcome-next')}</span>}
      </div>
      {items.length === 0 ? <p className="fleet-calm muted m-0">{t('attention-empty')}</p> : (
        <ul className="fleet-queue">
          {shown.map((row) => row.kind === 'one' ? rowOf(row.item, true) : card(row.key, `fleet-ask fleet-ask--many${each.has(row.key) ? ' fleet-ask--open' : ''}`, 'stack',
            <span className="fleet-ask__name">{row.agentKind ? t('fleet-same-ask', { count: row.items.length, kind: visible(row.agentKind), machine: visible(row.machine) }) : t('fleet-same-ask-any', { count: row.items.length, machine: visible(row.machine) })}</span>,
            <>
              <p className="fleet-ask__what fleet-ask__what--clamp" title={askOf(row.items[0] as AttentionItem)}>{askOf(row.items[0] as AttentionItem)}</p>
              {each.has(row.key) && <ul className="fleet-queue fleet-ask__each">{row.items.map((it) => rowOf(it, false))}</ul>}
            </>,
            <Button size="sm" aria-expanded={each.has(row.key)} onClick={() => toggleEach(row.key)}>{each.has(row.key) ? t('fleet-collapse') : t('fleet-review-each')}</Button>))}
        </ul>
      )}
      {onMore && rows.length > 1 && <Button className="fleet-more" onClick={onMore}>{t('shell-needs-more', { count: rows.length - 1 })}</Button>}
      {!onMore && rows.length > ATTENTION_SHOWN && <Button className="fleet-more" aria-expanded={all} onClick={() => setAll(!all)}>{all ? t('fleet-attention-less') : t('fleet-attention-more', { count: rows.length - ATTENTION_SHOWN })}</Button>}
      {/* Its own dwell and guards (a start's `useAnswerGuard`, a switch's `useSkipAnswer`), in this list's holds (the window's), with the
          raw answer: the dialog's guard holds the request, so this list's guard must not hold it first. */}
      {reviewed && <ShareHolds holds={guard.holds}>
        <ReviewDialog approval={reviewed.approval} agent={reviewed.agent} stale={!!stale} onResolve={onResolve ? (ok, choice) => onResolve(reviewed.approval, ok, choice) : undefined} onClose={() => setReviewing(undefined)} />
      </ShareHolds>}
    </section>
  );
}

// How another machine joins: a join code here, the command there, and (for the owner) the window that lets a machine join without a code.
// Home's first run and the Machines place's "Add a machine" (t-5295) show the same steps.
export function JoinSteps({ pairing }: { pairing?: PairingUi }) {
  const page = typeof window !== 'undefined' && window.location?.host ? window.location.host : '';
  // ADR-0067 Amendment A, A6: a machine joins at the hub's own address and CA, never through a way in; so a window opened at one does
  // not hand its name to the machine.
  const wayIn = viaWayIn(page, useContext(PublicNames));
  const host = page && !wayIn ? page : 'HUB:7443';
  return (
    <>
      {wayIn && <p className="fleet-empty__step-label m-0" data-way-in>{t('fleet-empty-way-in', { name: visible(page) })}</p>}
      {/* ADR-0065: the owner at this window opens the 10-minute window for a new machine (its own button); `agora join` there does the rest. */}
      {pairing && <div className="fleet-empty__step"><PairWindowControl ui={pairing} intro /></div>}
      {pairing?.onOpen && <span className="fleet-empty__step-label">{t('pair-window-manual')}</span>}
      <div className="fleet-empty__step"><span className="fleet-empty__step-label">1 · {t('fleet-empty-step-code')}</span><CopyChip text="agora hub code" /></div>
      <div className="fleet-empty__step"><span className="fleet-empty__step-label">2 · {t('fleet-empty-step-join')}</span><CopyChip text={`agora node enroll --hub wss://${host} --ca ca.pem --code XXXX-XXXX --id NAME`} /><span className="fleet-empty__step-label">{t('fleet-empty-ca')}</span></div>
    </>
  );
}

// What the page shows when there is no fleet yet, centred: where things stand and the next step. Commands are shown as they are typed.
// `guest`: the hub said this session is not the owner's (ADR-0049). A person sees only the projects the owner gave them, so an empty
// window means no project is theirs yet, and the owner's setup (join codes, enrollment) is not theirs to do (#904).
// `watching`: the hub said this person is a viewer (ADR-0106): nothing to start, so the first run says what they will see instead.
function FirstTerminal({ online, guest }: { online: readonly MachineModel[]; guest?: boolean }) {
  const known = useContext(MachineKinds);
  // No answer is not an empty list. An agent we cannot name in a shell is still installed.
  let offerInstall = !guest;
  for (const machine of online) {
    const report = known.get(machine.id);
    if (!report || machine.binary) { offerInstall = false; continue; }
    if (report.kinds.some((k) => k.installed)) offerInstall = false;
    // The line may be pasted into a shell. Only a plain command argument belongs here.
    const agent = report.kinds.find((k) => k.installed && /^[a-zA-Z0-9][a-zA-Z0-9._-]*$/.test(k.kind));
    if (agent) return <div className="fleet-empty__step">
      <span className="fleet-empty__step-label">{t('fleet-firstrun-cli', { machine: visible(machine.name) })}</span>
      <CopyChip text={`agora agent start ${agent.kind} --cwd .`} />
    </div>;
  }
  if (!offerInstall) return null;
  return <a className="mt-4 inline-block text-accent underline" href="#/settings/agents">{t('fleet-firstrun-install')}</a>;
}

export function FleetEmpty({ kind, machines, onStart, onRetry, pairing, guest, watching }: { kind: 'connecting' | 'offline' | 'empty' | 'first-run'; machines: readonly MachineModel[]; onStart?: (machine?: string) => void; onRetry?: () => void; pairing?: PairingUi; guest?: boolean; watching?: boolean }) {
  // Unfolded while the window for new machines is open, until the person folds or unfolds it: then their choice wins (t-5295).
  const [adding, setAdding] = useState<boolean>();
  const joinId = useId();
  const online = machines.filter((m) => m.online);
  const joining = adding ?? !!pairing?.window?.open;
  if (kind === 'connecting') return <div className="fleet-empty fleet-empty--wide" role="status" aria-busy="true"><p className="muted m-0">{t('fleet-loading')}</p>
      <div className="fleet-grid w-full" aria-hidden>{[0, 1, 2].map((i) => <div key={i} className="tile tile--compact"><Skeleton className="h-4 w-2/3" /><Skeleton className="h-3 w-full" /><Skeleton className="h-3 w-1/2" /></div>)}</div></div>;
  if (kind === 'offline') {
    return (
      <div className="fleet-empty kit-tone-idle" role="alert">
        <span aria-hidden className="kit-chip"><Icon name="machine" className="size-5" /></span>
        <h2 className="fleet-empty__title">{t('fleet-offline-title')}</h2>
        <p className="fleet-empty__text">{t('fleet-offline-text')}</p>
        {onRetry && <div className="fleet-empty__actions"><Button variant="primary" onClick={onRetry}>{t('link-retry')}</Button></div>}
      </div>
    );
  }
  if (kind === 'first-run' && watching) {
    return (
      <div className="fleet-empty kit-tone-accent">
        <span aria-hidden className="kit-chip"><Icon name="terminal" className="size-5" /></span>
        <h2 className="fleet-empty__title">{t('fleet-watch-title')}</h2>
        <p className="fleet-empty__text">{t('fleet-watch-text')}</p>
      </div>
    );
  }
  if (kind === 'first-run') {
    return (
      <div className="fleet-empty kit-tone-accent">
        <span aria-hidden className="kit-chip"><Icon name="terminal" className="size-5" /></span>
        <h2 className="fleet-empty__title">{t(online.length === 0 ? 'fleet-firstrun-away' : online.length === 1 ? 'fleet-firstrun-one' : 'fleet-firstrun-title')}</h2>
        <p className="fleet-empty__text">{t(online.length === 0 ? 'fleet-firstrun-offline' : 'fleet-firstrun-text')}</p>
        <div className="fleet-empty__actions">
          {online.length > 0 && onStart && <Button variant="primary" onClick={() => onStart(online.length === 1 ? online[0]?.id : undefined)}><Icon name="plus" />{t('action-start-agent')}</Button>}
          {/* Shows how a machine joins, here; it opens nothing by itself (the window for new machines has its own button). Not for a
              guest: adding a machine is the owner's setup (#904). */}
          {!guest && <Button aria-expanded={joining} aria-controls={joinId} onClick={() => setAdding(!joining)}><Icon name="machine" />{t('fleet-add-machine')}</Button>}
        </div>
        {online.length > 0 && <FirstTerminal online={online} guest={guest} />}
        {!guest && <div id={joinId} hidden={!joining} className="fleet-empty__join">{joining && <JoinSteps pairing={pairing} />}</div>}
      </div>
    );
  }
  if (guest) {
    return (
      <div className="fleet-empty">
        <Icon name="machine" className="size-8 text-muted" />
        <h2 className="fleet-empty__title">{t('fleet-guest-title')}</h2>
        <p className="fleet-empty__text">{t('fleet-guest-text')}</p>
      </div>
    );
  }
  return (
    <div className="fleet-empty kit-tone-accent">
      <span aria-hidden className="kit-chip"><Icon name="machine" className="size-5" /></span>
      <h2 className="fleet-empty__title">{t('fleet-empty-title')}</h2>
      <p className="fleet-empty__text">{t('fleet-empty-text')}</p>
      <JoinSteps pairing={pairing} />
      <a className="link mt-2" href="#/machines">{t('fleet-empty-machines')}</a>
    </div>
  );
}

// Home: the fleet as a console (docs/ux/visual-language.md, "Glance"). Everything is derived from the props (render is pure): the counts,
// the queue of what needs you and the tiles are one memoised pass over the list; the clock only moves the times.
export function FleetConsole({ fleet, machines, approvals, usage, link, now, onOpen, onStart, onResolve, onReview, onRetry, pairing, guest, watching, onMore, framed, queue = true, listed = false, endedAside = false, onNeeds }: {
  fleet: readonly AgentTileModel[];
  machines: readonly MachineModel[];
  approvals: readonly ApprovalModel[];
  usage?: UsageSummary;
  link: LinkState;
  now: number;
  onOpen: (agentId: string) => void;
  onStart?: (machine?: string) => void;
  onResolve?: (a: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => void;
  onReview?: () => void;
  onRetry?: () => void;
  // ADR-0065: machines asking to join (only for an owner's session), and the switch that lets them.
  pairing?: PairingUi;
  // The hub said this session is not the owner's (see FleetEmpty).
  guest?: boolean;
  watching?: boolean;
  // t-3703: the shell's Home: the first request only, and a link to the Needs you place for the rest.
  onMore?: () => void;
  // t-4241: Home as the window shell's frame draws it (docs/ux/mockups/2026-12-shell/notes-199.md, "Home"): no stat tiles (the status bar
  // and the request card say those counts), no Group by control (the Agents list's own; Home groups by project, which reads best), and
  // (t-4419) nothing between the head and the request or over the grid: no error line and no model select.
  framed?: boolean;
  /** t-11053 (ADR-0024 Amendment C): false where the list beside it shows what needs you (Home's Overview): no request card, no join
   *  card, and no tile says its request. */
  queue?: boolean;
  /** Home's Overview while Home's list is open beside it (the maintainer's (b), 2026-12-20): the list shows what needs you, so the
   *  Overview has no "Needs you" group. */
  listed?: boolean;
  /** With `listed`: the head's "N need you" is a link that opens the first request. */
  onNeeds?: () => void;
  /** Home's Overview while Home's quiet right column holds "Finished or failed" (ADR-0024 Amendment D, move 2): no such group here. */
  endedAside?: boolean;
}) {  const roles = useAgentRoles();

  const view = useMemo(() => fleetView(fleet, approvals, machines, pairing?.cards), [fleet, approvals, machines, pairing?.cards]);
  const [filter, setFilter] = useState<FleetFilter | undefined>();
  const chosen = useGroupBy();
  const by = framed ? 'project' : chosen;
  const groupId = useId();
  const spread = useMemo(() => projectSpread(fleet), [fleet]);
  const numbers = useMemo(() => agentNumberLabels(fleet), [fleet]);
  // ADR-0123: one provider or one model at a time; offered once the agents run on more than one.
  const [pick, setPick] = useState<string | undefined>();
  const picks = useMemo(() => modelPicks(view.sorted), [view.sorted]);
  const picked = useMemo(() => (pick ? view.sorted.filter((a) => matchesModelPick(a, pick)) : view.sorted), [view.sorted, pick]);
  const groups = useMemo(() => groupFleet(picked, machines, by, filter), [picked, machines, by, filter]);
  // t-4419 (R5-2): the shell's Home has no model select and no error chip over its grid (a failed agent's card says Failed).
  const hasPicks = !framed && (!!pick || picks.providers.length > 1 || picks.models.length > 1);
  // t-4358: the head's facts: "10 agents on 4 machines · 3 need you" (live agents and the machines they run on; what needs you as the
  // status bar counts it).
  const live = fleet.filter((a) => !a.closed);
  const homeFacts = t('home-head-facts', { agents: live.length, machines: new Set(live.map((a) => a.machineId || a.machine)).size });
  const needsWords = view.counts.needs > 0 ? t('ide-status-needs', { count: view.counts.needs }) : '';
  const empty = emptyKind(link, fleet.length + approvals.length, machines.length);
  // ADR-0136: disks running low on online machines lead the "Needs you" area (in the window shell, one line below the agents: t-4241).
  const disks = useMemo(() => diskAlerts(machines), [machines]);
  const asks = useMemo(() => {
    const m = new Map<string, string>();
    for (const x of approvals) if (!m.has(x.agentId)) m.set(x.agentId, askText(x));
    return m;
  }, [approvals]);
  // t-5391 (UI round 9, C): a request is said once. A tile whose request a card above it says shows only its state ("Needs you"); the
  // others, still waiting under "N more", keep their ask on their tile.
  const [allAsks, setAllAsks] = useState(false);
  const carded = useMemo(() => cardedAgents(shownRows(collapseAttention(view.attention), !!onMore, allAsks)), [view.attention, onMore, allAsks]);

  const body = empty ? (
    <>
      <DiskAlertsBlock alerts={disks} />
      {queue && view.attention.length > 0 && <AttentionQueue items={view.attention} machines={machines} now={now} onOpen={onOpen} onResolve={onResolve} onReview={onReview} stale={link !== 'live'} pairing={pairing} numbers={numbers} onMore={onMore} />}
      {pairing && <PairRecentList recent={pairing.recent} />}
      <FleetEmpty kind={empty} machines={machines} onStart={onStart} onRetry={onRetry} pairing={pairing && (empty === 'empty' || empty === 'first-run') && link === 'live' ? pairing : undefined} guest={guest} watching={watching} />
    </>
  ) : (
    <>
      {!framed && <DiskAlertsBlock alerts={disks} />}
      {framed && <header className="fleet-home-head" data-home-head>
        <h2 className="fleet-home-head__title">{t('home-title')}</h2>
        <span className="muted">{homeFacts}{needsWords && <> · {listed && onNeeds
          ? <button type="button" className="link" onClick={onNeeds} data-home-needs-link="">{needsWords}</button> : needsWords}</>}</span>
      </header>}
      {queue && (!framed || view.attention.length > 0) && <AttentionQueue items={view.attention} machines={machines} now={now} onOpen={onOpen} onResolve={onResolve} onReview={onReview} stale={link !== 'live'} pairing={pairing} numbers={numbers} onMore={onMore} review={framed} all={allAsks} onAll={setAllAsks} />}
      {pairing && <PairRecentList recent={pairing.recent} />}
      {pairing?.window?.open && <PairWindowControl ui={pairing} />}
      <section className="fleet-groups" aria-label={t('fleet-panel')}>
        {!framed && <div className="fleet-tools">
          {!framed && <GroupByControl by={by} onChange={saveGroupBy} />}
          {hasPicks && <ModelPick value={pick} picks={picks} onChange={setPick} />}
          {filter && !framed && <p className="fleet-tools__filter m-0" role="status">{t('fleet-filter-active', { name: t(FILTER_WORD[filter]) })} <button type="button" className="link" onClick={() => setFilter(undefined)}>{t('fleet-filter-clear')}</button></p>}
        </div>}
        {groups.length === 0 && <p className="muted m-0">{t('fleet-filter-none')}</p>}
        {/* t-4358: the frame's Home is short cards, most urgent first, each naming its machine and project; ADR-0024 Amendment B (K6)
            puts them under three headings by state: Working, Finished or failed, Stopped or idle. */}
        {framed && groups.length > 0 && homeGroups(groups.flatMap((g) => g.agents)).filter((g) => !(listed && g.key === 'waiting') && !(endedAside && g.key === 'ended')).map((g) => (
          <section key={g.key} className="fleet-home-group" aria-labelledby={`${groupId}-${g.key}`}>
            <h3 id={`${groupId}-${g.key}`} className="fleet-home-group__title">{t(`home-group-${g.key}`)}<GroupCount group={g} /></h3>
            {/* ADR-0024 Amendment D, move 4 (t-12121): the Working group is cards (what each does, its model, how long); the others stay. */}
            <div className={`fleet-grid fleet-grid--home${g.key === 'working' ? ' fleet-grid--work' : ''}`}>
              {leaderFirst(g.agents, roles).map((a) => <Fragment key={a.id}><AgentTile agent={a} onOpen={onOpen} context={{ group: 'project', ask: asks.get(a.id), carded: !queue || carded.has(a.id), now, stale: link !== 'live', number: numbers.get(a.id), short: true, working: g.key === 'working' }} /><CloseConfirm agent={a} where="row" /></Fragment>)}
            </div>
          </section>
        ))}
        {!framed && groups.map((g) => (
          <section key={g.key} className={`fleet-group${g.online ? '' : ' fleet-group--offline'}`} aria-label={groupTitle(g, by)}>
            <header className="fleet-group__head">
              {by === 'machine' && <span aria-hidden className={`fleet-dot ${g.online ? 'bg-finished' : 'bg-unknown'}`} />}
              <h3 className="fleet-group__name">{groupTitle(g, by)}</h3>
              <span className="muted">{t('ide-status-agents', { count: g.agents.length })}</span>
              {by === 'project' && sharedAcross(spread.get(g.key)) && <ProjectChip spread={spread.get(g.key) as ProjectSpread} />}
              {by === 'machine' && !g.online && g.machine && <span className="muted">{t('fleet-offline-since', { when: ago(g.machine.lastSeenMs, now) })}</span>}
              <span className="flex-1" />
              {by === 'machine' && g.online && onStart && <button type="button" className="ide-iconbtn" onClick={() => onStart(g.machine?.id)} aria-label={t('fleet-start-on', { machine: visible(g.name) })} title={t('fleet-start-on', { machine: visible(g.name) })}><Icon name="plus" /></button>}
            </header>
            {by === 'machine' && !g.online && <p className="muted m-0">{t('fleet-offline-note')}</p>}
            {by === 'project' && sharedAcross(spread.get(foldProjectId(g.key))) && <p className="muted m-0 text-xs">{t('fleet-same-project-on', { machines: (spread.get(foldProjectId(g.key)) as ProjectSpread).machines.map(visible).join(', ') })}</p>}
            {by === 'project' && spread.get(foldProjectId(g.key)) && <ProjectHint spread={spread.get(foldProjectId(g.key)) as ProjectSpread} />}
            {g.agents.length === 0 ? (g.online ? <p className="muted m-0">{t('fleet-no-agents-here')}</p> : null) : (
              <div className="fleet-grid">
                {/* t-3729: a tile's right-click menu may ask to close its agent; the confirm is drawn here (one per ask, CloseAgent.tsx). */}
                {leaderFirst(g.agents, roles).map((a) => <Fragment key={a.id}><AgentTile agent={a} onOpen={onOpen} context={{ group: by, ask: asks.get(a.id), carded: carded.has(a.id), now, stale: link !== 'live', number: numbers.get(a.id), same: by !== 'project' && a.projectId && sharedAcross(spread.get(foldProjectId(a.projectId))) ? spread.get(foldProjectId(a.projectId)) : undefined }} /><CloseConfirm agent={a} where="row" /></Fragment>)}
              </div>
            )}
          </section>
        ))}
      </section>
      {/* t-4241: in the window shell a low disk is one quiet line below the agents; the request stays Home's first thing. */}
      {framed && <DiskAlertsLine alerts={disks} />}
    </>
  );

  return (
    <div className="fleet-console">
      {!empty && !framed && <div className="fleet-console__bar"><FleetSummary counts={view.counts} filter={filter} onFilter={setFilter} /></div>}
      {link === 'offline' && !empty && (
        <p role="status" className="fleet-stale">
          <span>{t('fleet-offline-stale')}</span>
          {onRetry && <button type="button" className="button" onClick={onRetry}>{t('link-retry')}</button>}
        </p>
      )}
      {body}
    </div>
  );
}
