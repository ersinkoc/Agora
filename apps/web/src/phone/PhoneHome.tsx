import { InitialConnection } from '../net/agentLife';
import { QuietNote, StateAvatar } from '../components/StateAvatar';
import { useResume } from '../components/useResume';
import { FlowEndCards, useFlowEndCount } from '../components/FlowEndCard';
import { GiveRefusedCards, useGiveNoticeCount } from '../components/GiveRefusedCard';
import { PublicNames } from '../components/SignedIn';
import { shownState } from '../components/StateBadge';
import { useContext, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type ReactNode } from 'react';
import { t } from '../i18n';
import { endedWithError, interruptedNow, type AgentTileModel, type ResumeAction } from '../model';
import { resumeReasonKey } from '../net/directory';
import { diskAlerts, visible, type ApprovalModel, type BoardModel } from '../net/view';
import { DiskAlertsLine } from '../components/MachineGauges';
import { dismiss, dismissedIds, subscribeDismissed } from '../net/dismissed';
import { Icon } from '../components/Icon';
import { NoAskBadge } from '../components/NoAskBadge';
import { FinishedMark } from '../components/FinishedMark';
import { showsUnread, teamUnread } from '../components/UnreadChip';
import { AsksLessChip } from '../components/AllowAlways';
import { ThemePicker } from '../components/ThemePicker';
import { BrandMark, Callout, RoleBadge, StatusPill, Tag } from '../components/kit';
import { useAgentRoles } from '../components/useAgentRole';
import { PhoneBar, PhoneMoreLink } from './PhoneFrame';
import { byMachine, moreBack, needsYou, PHONE_DETAILS, phoneProjectHash } from './nav';
import { keepPhoneBoard } from './boardChoice';
import { askOpenTask, phoneBoardKey } from '../components/boardQuery';
import { useReviews } from '../components/ReviewsWait';
import { needsCount } from '../net/homeQueue';
import { decidableInline, emptyKind } from '../net/fleet';
import { FleetEmpty } from '../components/FleetConsole';
import { PairCards, PairRecentList, PairWindowControl, type PairingUi } from '../components/Pairing';
import { modelWords } from '../components/ModelChip';
import { Explorer } from '../components/Explorer';
import { projectSpread } from '../net/fleet';
import { fleetWords, useFleetCounts } from '../shell/FleetRing';
import { saveGroupBy, useGroupBy } from '../net/fleetPrefs';
import { type PhoneCommon, doingOf, machineName, PhoneShell } from './PhoneScreen';
import { type PhoneAsk, useAskGuard, TrustCallout, PhoneRequest } from './PhoneRequests';
import { PhoneMore } from './PhoneMore';

// t-14016: an agent its machine's restart interrupted, on Home: its row opens it as any row; beside it the wide list's one action, Resume
// or Start again. A process from before the restart that still runs gets no action here: Stop it is on the agent's page, not one tap
// away in a list.
function InterruptedRow({ agent: a, onOpen, resume, resuming, error }: { agent: AgentTileModel; onOpen: (id: string) => void;
  resume?: (agent: AgentTileModel, action: ResumeAction) => void; resuming: boolean; error?: string }) {
  const action = a.interrupted?.stillRunning ? undefined : a.interrupted?.resumable ? 'resume' : 'again';
  // t-14016: under its heading the row says no state (the heading does; a reader still hears it) and no chevron, so the whole name
  // fits beside the button at 320 px; the button keeps its place inside the card's padding.
  return <li>
    <div className="flex items-center gap-2 pe-3">
      <AgentRowButton agent={a} onOpen={onOpen} interrupted />
      {resume && action && <button type="button" className="button flex-none" disabled={resuming} onClick={() => resume(a, action)} data-phone-resume>
        {t(action === 'resume' ? 'action-resume' : 'action-start-again')}
      </button>}
    </div>
    {a.interrupted?.reasonKey && <p className="m-0 px-3 pb-2 text-caption text-muted wrap-anywhere" data-interruption-reason="">{t(a.interrupted.reasonKey)}</p>}
    {error && <p role="alert" className="m-0 px-1 text-caption text-danger">{t(resumeReasonKey(error))}</p>}
  </li>;
}

const NO_BOARDS: readonly BoardModel[] = [];

// One agent in a list: its avatar (who it is), its name and where it works, what it is doing now (ADR-0161), then its state as a pill.
function AgentRow(props: { agent: AgentTileModel; doing?: string; onOpen: (id: string) => void }) {
  return <li><AgentRowButton {...props} /></li>;
}

function AgentRowButton({ agent: a, doing, onOpen, interrupted }: { agent: AgentTileModel; doing?: string; onOpen: (id: string) => void;
  interrupted?: boolean }) {
  const roles = useAgentRoles();
  return (
      <button type="button" className={`phone-row phone-row--agent${a.closed ? ' phone-row--closed' : ''} min-w-0 flex-1`} data-phone-failed={endedWithError(a) ? '' : undefined} onClick={() => onOpen(a.id)}>
        <StateAvatar agent={a} size="m" role={roles.get(a.id)} needsYou={a.state === 'needs-you' && !a.closed} />
        <span className="min-w-0 flex-1">
          {/* t-5806: its team role after the name, one letter (the word is its accessible name and tooltip); the name gives way first. */}
          <span className="flex min-w-0 items-center gap-1.5">
            <span className={`phone-row__name min-w-0 font-medium text-ink ${interrupted ? 'wrap-anywhere' : 'truncate'}`}>{visible(a.name)}</span>
            <RoleBadge {...roles.get(a.id)} compact />
          </span>
          {/* Line two: what it is doing now (ADR-0161), then where it works; the facts at its end are cut first, so the row stays one
              size. */}
          <span className="phone-row__facts flex min-w-0 text-caption text-muted">
            {showsUnread(a) && <span className="me-1.5 flex-none text-ink" data-phone-unread>{t('agent-unread', { count: a.unreadMessages ?? 0 })}</span>}
            {doing && <span className="min-w-[5rem] max-w-[70%] shrink truncate text-ink" dir="auto" data-phone-doing>{visible(doing)}</span>}
            <span className={`${doing ? 'phone-doing ms-1.5 ' : ''}min-w-0 flex-1 truncate`}>{a.runsInside && !a.closed ? `${t('agent-runs-inside', { name: visible(a.runsInside.name) })} · ` : ''}{visible(a.project || a.workspace)}{a.branch ? ` · ${visible(a.branch)}` : ''}{modelWords(a) ? ` · ${modelWords(a)?.short}` : ''}</span>
          </span>
        </span>
        <NoAskBadge agent={a} />
        <AsksLessChip agent={a} />
        <FinishedMark agentId={a.id} />
        <QuietNote agent={a} className="flex-none text-caption text-muted" />
        {interrupted ? <span className="sr-only">{shownState(a).short}</span> : <>
          <StatusPill state={shownState(a).state} label={shownState(a).short} failed={endedWithError(a)} ringed />
          <Icon name="chevron" className="size-4 flex-none text-muted rtl:rotate-180" />
        </>}
      </button>
  );
}

// How many request cards Home shows before "Show N more" (t-11613, agent-272's decision B).
export const FOLD_ASKS = 3;

// The list screens (t-4269): Home is every request, as cards with their wide Allow (the first FOLD_ASKS, then "Show N more"), and every machine
// with its agents, and a low disk as one quiet line under them; Needs you (#/needs) is Home with every card unfolded; Agents lists the
// machines and their agents. No list repeats a request in a bar at the bottom (that bar stays on an agent's own screen). Tapping an agent opens it.
export function PhoneHome({ view: asked = 'home', agents, machines, approvals, onResolve, untrusted, notice, boards, link, onOpen, onStart, onCommand, onLock, onPreview, previewUnseen, start, pairing, guest, watching, onResume }: PhoneCommon & {
  /** t-14016: Resume or Start again from the list for an agent its machine's restart interrupted, as the wide window's list offers. */
  onResume?: (agent: AgentTileModel, action: ResumeAction) => Promise<string | undefined>;
  // t-4421: More is a list screen too, with the bar and no requests (S7a: reached from Home's header, so it has Back).
  view?: 'home' | 'needs' | 'agents' | 'more';
  agents: readonly AgentTileModel[];
  link: 'connecting' | 'live' | 'offline';
  onOpen: (id: string) => void;
  onStart?: () => void;
  onCommand?: () => void;
  onLock?: () => void;
  onPreview?: () => void;
  previewUnseen?: boolean;
  start?: ReactNode;
  // ADR-0065: machines asking to join, for an owner's session.
  pairing?: PairingUi;
  // The hub said this session is not the owner's: an empty window says no project is theirs yet (#904).
  guest?: boolean;
  watching?: boolean;
}) {
  // t-11613 (agent-272's decision B): Needs you is Home's list. Home lists every request card at its top, folded to the first
  // FOLD_ASKS with "Show N more" in place; #/needs stays an address and lands on Home with every card unfolded.
  const initial = useContext(InitialConnection);
  const needsAddress = asked === 'needs';
  const view = needsAddress ? 'home' : asked;
  // Unfolded once asked, and always on #/needs (the same Home stays drawn when the address changes to it).
  const [unfoldAsked, setUnfolded] = useState(false);
  const unfolded = unfoldAsked || needsAddress;
  // Show more removes its own button. Continue at the first new card, never on an answer.
  const needsList = useRef<HTMLDivElement>(null);
  const focusMore = useRef(false);
  useLayoutEffect(() => {
    if (!focusMore.current) return;
    focusMore.current = false;
    const first = needsList.current?.children[FOLD_ASKS];
    if (first instanceof HTMLElement && first.matches('div[tabindex="-1"], ul[tabindex="-1"]')) {
      first.focus({ preventScroll: true });
    }
  }, [unfoldAsked]);
  const cleared = useSyncExternalStore(subscribeDismissed, dismissedIds, dismissedIds);
  // The public-address row above the cards moves them too (the ask guard below).
  const publicNames = useContext(PublicNames);
  const fleet = useMemo(() => agents.filter((a) => !(a.closed && cleared.has(a.id))), [agents, cleared]);
  const doing = useMemo(() => doingOf(boards), [boards]);
  const by = useGroupBy();
  const spread = useMemo(() => projectSpread(fleet), [fleet]);
  // t-19180: agents that ended with an error are far down, under their machines, so the line says them, first,
  // and a tap on that word brings the first of them into view.
  const failed = fleet.filter((a) => endedWithError(a)).length;
  const failedWord = failed > 0 && t('phone-fleet-failed', { count: failed });
  const others = fleetWords(useFleetCounts(fleet));
  const counts = [failedWord, others].filter(Boolean).join(', ');
  const showFailed = (at: HTMLElement) => {
    const row = at.closest('.phone')?.querySelector<HTMLElement>('[data-phone-failed]');
    row?.scrollIntoView({ block: 'center' });
    row?.focus({ preventScroll: true });
  };
  const reviews = useReviews(boards ?? NO_BOARDS);
  const unread = teamUnread(fleet);
  const needs = needsYou(approvals, fleet);
  const pairs = pairing?.cards.length ?? 0;
  // ADR-0155 Amendment B: gives that wait for the owner's OK to type, listed under the requests (so one appearing never moves them).
  const giveCount = useGiveNoticeCount();
  const flowEnds = useFlowEndCount();
  const gives = giveCount + flowEnds;
  // t-16411: the bottom bar counts the agents that wait, as the window's left bar and Home's title do (needsCount, flow ends in it).
  const barCount = needsCount({ approvals, fleet, flowEnds }) + pairs + giveCount;
  const groups = useMemo(() => byMachine(fleet, machines), [fleet, machines]);
  // t-14016: the same Resume as the agent's own page and the wide window's list (useResume, link-aware).
  const { resume, resuming, resumeError } = useResume(onResume, link !== 'live');
  const empty = emptyKind(link, fleet.length + approvals.length, machines.length);
  // ADR-0136: disks running low on online machines; on Home one quiet line under the agents (t-4269, as the window's Home).
  const disks = useMemo(() => diskAlerts(machines), [machines]);
  const stale = link !== 'live';
  const whereOf = (x: ApprovalModel, agent?: AgentTileModel) => agent?.machine || x.machineName || machineName(machines, x.node);
  // What this screen lists of what needs you: Home all of it (folded until "Show N more"), Agents and More none.
  const listed = view !== 'home' ? [] : unfolded ? needs : needs.slice(0, FOLD_ASKS);
  // t-4419: the requests unfolded by Review on this screen; any other request with something to read is short (a start or a switch has
  // its own card, read whole).
  const [reading, setReading] = useState<ReadonlySet<string>>(() => new Set());
  const shortAsk = (x: ApprovalModel) => !x.start && !x.skip && !x.skipUnknown && !decidableInline(x) && !reading.has(x.id);
  const asks = listed.flatMap((n): PhoneAsk[] => (n.kind === 'approval' ? [{ approval: n.approval, agent: n.agent, machine: whereOf(n.approval, n.agent), docked: false, short: shortAsk(n.approval), untrusted: !!untrusted?.(n.approval.node) }] : []));
  const byId = new Map(asks.map((a) => [a.approval.id, a]));
  const refusing = asks.filter((a) => a.untrusted);
  const distrusted = [...new Set(refusing.map((a) => a.machine))];
  const asksHere = view === 'home';
  const pairsHere = asksHere && pairing && pairs > 0;
  // Everything above the cards that can move them: the notice, the link row, requests to join, the trust callout, and the items listed
  // among the cards (on Home the one shown: a swap restarts the dwell).
  const guard = useAskGuard(asks, stale, [view, notice ?? '', link, pairsHere ? pairing.cards.map(c => [c.id, c.nameTaken]) : [], pairing?.recent.length ?? 0, !!pairing?.window?.open, !!(pairing?.window?.open && pairing?.loopbackOnly === true), empty, distrusted,
    listed.map((n) => (n.kind === 'agent' ? n.agent.id : n.approval.id)), publicNames.join('\n')]);
  const title = t(view === 'agents' ? 'console-agents' : view === 'more' ? 'layout-more' : 'home-title');
  const rest = needs.length - listed.length;
  return (
    <PhoneShell label={title}
      top={<>
        {view === 'home' && <BrandMark size="m" />}
        {/* S7a: More and Needs you are reached from Home, so they lead back to it. */}
        {view === 'more' && <a className="phone-iconbtn" href={moreBack() ?? '#/'} aria-label={t(moreBack() ? 'phone-back-project' : 'phone-back-home')} title={t(moreBack() ? 'phone-back-project' : 'phone-back-home')}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></a>}
        <h1 className="phone-title">{title}</h1>
        {view === 'agents' && onStart && <button type="button" className="phone-iconbtn" onClick={onStart} aria-label={t('phone-start')} title={t('phone-start')}><Icon name="plus" className="size-5" /></button>}
        {/* t-4361: Search in the top bar as the frame has it. */}
        {onCommand && <button type="button" className="phone-iconbtn" onClick={onCommand} aria-label={t('phone-search')} title={t('phone-search')}><Icon name="search" className="size-5" /></button>}
        {/* S7a (ADR-0024 Amendment C): Home's header has Settings; every place of the bar has More (t-11613). */}
        {view === 'home' && <a className="phone-iconbtn" href="#/device" data-phone-settings aria-label={t('device-link')} title={t('device-link')}><Icon name="settings" className="size-5" /></a>}
        {view !== 'home' && <ThemePicker />}
        {/* agent-272's N1: ⋯ is last in every header, after the place's own actions. */}
        {(view === 'home' || view === 'agents') && <PhoneMoreLink />}
      </>}
      // agent-272's N3: More is opened from any place's ⋯, so it marks no place of the bar (a marked Home under it would mislead).
      bottom={<PhoneBar current={view === 'agents' ? 'agents' : view === 'more' ? undefined : 'home'} needs={barCount} />}>
      {notice && <div className="phone-notice"><Callout tone="danger" icon="warn" title={notice} alert /></div>}
      {pairsHere && <section id="phone-pair" className="phone-section" aria-label={t('attention-title')}>
        <h2 className="phone-section__title">{t('pair-section', { count: pairs })}</h2>
        <div className="grid gap-2"><PairCards ui={pairing} guard={guard} /></div>
      </section>}
      {empty && (view === 'home' || view === 'agents') && <FleetEmpty kind={empty} machines={machines} onStart={onStart ? () => onStart() : undefined} pairing={pairing && (empty === 'empty' || empty === 'first-run') && link === 'live' ? pairing : undefined} guest={guest} watching={watching} />}
      {pairing && asksHere && <div className="px-3"><PairRecentList recent={pairing.recent} /></div>}
      {pairing?.window?.open && !empty && asksHere && <div className="px-3"><PairWindowControl ui={pairing} /></div>}
      {listed.length > 0 && <section className="phone-section" aria-label={t('attention-title')} data-phone-needs>
        {/* t-4479 (the round 5 close audit, gap 5): no heading over the requests, on Home as on their own screen; the card starts the
            list, the bottom bar has the count, and "N more in Needs you" follows. The section keeps the name for a screen reader. */}
        <TrustCallout machines={distrusted} nodes={[...new Set(refusing.map((a) => a.approval.node))]} />
        <div ref={needsList} className="grid gap-2">
          {listed.map((n) => n.kind === 'approval'
            // `byId` is built from these same items, so every request listed here is in it.
            ? <PhoneRequest key={n.approval.id} ask={byId.get(n.approval.id)!} guard={guard}
              onResolve={onResolve} onOpen={n.agent ? () => onOpen(n.approval.agentId) : undefined}
              onRead={() => setReading((cur) => new Set(cur).add(n.approval.id))} />
            : <ul key={n.agent.id} tabIndex={-1} className="phone-list phone-list--needs"><AgentRow agent={n.agent} doing={doing(n.agent)} onOpen={onOpen} /></ul>)}
        </div>
        {rest > 0 && <button type="button" className="phone-more" data-phone-needs-unfold onClick={(event) => {
          focusMore.current = event.detail === 0;
          setUnfolded(true);
        }}>{t('phone-needs-show-more', { count: rest })}</button>}
      </section>}
      {asksHere && gives > 0 && <section className="phone-section" aria-label={t('attention-title')}><div className="grid gap-2"><GiveRefusedCards /><FlowEndCards /></div></section>}
      {!initial && needsAddress && needs.length === 0 && pairs === 0 && gives === 0 && <p className="muted m-0 p-4" data-phone-needs>{t('attention-empty')}</p>}
      {/* t-4361: Agents is the window's agent list (its filter, the four groupings and its short rows); Home keeps the machines. */}
      {view === 'agents' && !empty && <div className="phone-agents"><Explorer embedded sheet stale={link !== 'live'} by={by} onBy={saveGroupBy} spread={spread} fleet={fleet} machines={machines} open={[]}
        projects={[]} project="" onProject={() => {}} onToggle={onOpen} onCollapse={() => {}} onDismiss={(ids) => dismiss(ids)} watching={watching} doingOf={doing}
        onResume={resume} resuming={resuming} resumeError={resumeError} /></div>}
      {view === 'more' && <PhoneMore agents={fleet} machines={machines} onStart={onStart} onLock={onLock} onPreview={onPreview} previewUnseen={previewUnseen} onOpen={onOpen} />}
      {/* t-17929: how many work and stand idle, in one line. Under the requests, so a changed count never moves an answer. */}
      {view === 'home' && counts && <p className="phone-fleetline" data-phone-fleet="">{stale ? t('machine-health-stale', { reason: counts })
        : failedWord ? <><button type="button" className="phone-fleetline__failed" data-phone-show-failed="" onClick={(e) => showFailed(e.currentTarget)}>{failedWord}</button>{others && `, ${others}`}</> : counts}</p>}
      {/* t-19180: a report that waits for the person's decision, in the side panel's words: its project's tasks, with the first one open. Like
          the unread row, it is left out while the link is down: neither could say that it is old. */}
      {view === 'home' && !stale && reviews[0] && <a className="phone-more phone-more--quiet" href={phoneProjectHash(reviews[0].board.projectId, 'columns')} data-phone-home-reviews=""
        onClick={() => { const { board, task } = reviews[0]!; keepPhoneBoard(board, boards ?? NO_BOARDS); askOpenTask(phoneBoardKey(board), task.id); }}>
        {t('attention-reviews', { count: reviews.length })}<Icon name="chevron" className="size-4 flex-none rtl:-scale-x-100" /></a>}
      {/* The bar counts what waits for the person alone, so unread mail is one quiet row here, as the window's Home has it. */}
      {view === 'home' && !stale && unread > 0 && <a className="phone-more phone-more--quiet" href={PHONE_DETAILS.messages} data-phone-home-unread="">{t('phone-home-unread', { count: unread })}<Icon name="chevron" className="size-4 flex-none rtl:-scale-x-100" /></a>}
      {view === 'home' && groups.length === 0 && !empty && <p className="muted m-0 p-4">{t('ide-welcome-none')}</p>}
      {view === 'home' && groups.map((g) => (
        <section key={g.id} className="phone-section" aria-label={visible(g.name)}>
          <h2 className="phone-section__title">
            <span aria-hidden className={`size-2 flex-none rounded-full ${g.online ? 'bg-finished' : 'bg-unknown'}`} />
            <span className="min-w-[min(8ch,100%)] flex-1 wrap-anywhere">{visible(g.name)}</span>
            {!g.online && <Tag>{t('phone-offline')}</Tag>}
          </h2>
          {g.agents.length === 0 ? <p className="muted m-0 px-1">{t('phone-no-agents')}</p>
            : g.agents.some((a) => !interruptedNow(a)) && <ul className="phone-list">{g.agents.filter((a) => !interruptedNow(a)).map((a) => <AgentRow key={a.id} agent={a} doing={doing(a)} onOpen={onOpen} />)}</ul>}
          {/* t-14016 (ADR-0060): the agents its restart interrupted, once, apart under their machine, as the wide window's list has them. */}
          {g.agents.some(interruptedNow) && <div role="group" aria-label={t('interrupted-section')} data-phone-interrupted>
            {/* The why ("It was running when its machine stopped") is on the agent's page: a title no finger can read is left out. The
                heading is the long words, one line at 320 px in both languages (agent-301's pictures). */}
            <h3 className="m-0 px-1 pt-2 pb-1 text-caption font-normal text-muted">{t('interrupted-section')}</h3>
            <ul className="phone-list">{g.agents.filter(interruptedNow).map((a) => <InterruptedRow key={a.id} agent={a} onOpen={onOpen} resume={resume} resuming={resuming === a.id} error={resumeError?.id === a.id ? resumeError.code : undefined} />)}</ul>
          </div>}
        </section>
      ))}
      {view === 'home' && disks.length > 0 && <div className="phone-diskline"><DiskAlertsLine alerts={disks} /></div>}
      {start}
    </PhoneShell>
  );
}
