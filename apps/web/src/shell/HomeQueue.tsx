// Home (ADR-0024 Amendment C, concept A; t-11053 S5c; docs/ux/mockups/2026-12-places, Home): one list of what is waiting for the person:
// Needs you (the request that runs out first on top), Review (reports waiting for their decision), Unread (rooms and conversations with
// messages their agents have not read) and, last, the Overview. The main area shows the chosen one: a request with Allow and Deny, a machine
// asking to join, a report with Accept and Return to Backlog, or the Overview, today's agents by state. Answers are the same signed ones the old
// Needs you place and the Board send, through the same components (NeedsRequest, PairRequest, BoardReview): no row answers anything.
import { StateAvatar } from '../components/StateAvatar';
import { Fragment, useContext, useEffect, useMemo } from 'react';
import { t } from '../i18n';
import { AskTimes } from '../components/AskTimes';
import { askKind, askTitle } from '../components/ApprovalRequest';
import { MiddleEllipsis } from '../components/MiddleEllipsis';
import { BoardEditContext } from '../components/boardContexts';
import { waitsForReview } from '../net/boardEdit';
import { BoardReview } from '../components/BoardReview';
import { useReviews } from '../components/ReviewsWait';
import { Details } from '../components/Inspector';
import { ApprovalCard } from '../components/ApprovalCard';
import { Button } from '../components/kit';
import { requestShown, useAnswerGuard } from '../components/useAnswerGuard';
import { FleetConsole } from '../components/FleetConsole';
import { FlowEndCards } from '../components/FlowEndCard';
import { GiveNotices, GiveRefusedCards } from '../components/GiveRefusedCard';
import { Icon } from '../components/Icon';
import { ListGroup, ListRow } from '../components/kit';
import { AgentTile } from '../components/AgentTile';
import { CloseConfirm } from '../components/CloseAgent';
import { PairRequest } from '../components/PairRequest';
import { peerText } from '../components/pairChoice';
import { useAgentMenu } from '../components/agentMenu';
import { teamUnread } from '../components/UnreadChip';
import { HOME_NEEDS_ALL, HOME_OVERVIEW, homeNeedsItem, homeReviewItem, needsCount, needsQueue, parseHomeItem, reviewQueue, unreadQueue, workingAgents, type ReviewEntry, UNREAD_SHOWN } from '../net/homeQueue';
import { workingCounts } from '../net/fleet';
import { visible } from '../net/view';
import { visibleText } from '../net/untrustedText';
import { chatLabel } from './ChatPlace';
import { MainHead } from './mainHead';
import { NeedsRequest } from './NeedsRequest';
import type { PanelState } from '../layout/panels';
import type { PlaceProps } from './place';
import { SideHead } from './sideHead';
import { flowKey } from '../flows/flowSource';
import { EndedInSideContext, SideShownContext } from './sideShown';

/** How many working agents Home shows under a request or a report (the rest are in the Overview). */
const WORKING_SHOWN = 5;

/** The chosen item's name for the header's breadcrumb: the request's title, the report's task, or Overview. */
export function homeItemLabel(s: PanelState, item: string): string | undefined {
  const at = parseHomeItem(item);
  if (!at) return undefined;
  if (at.kind === 'overview') return t('home-overview');
  if (at.kind === 'needs-all') return t('attention-title');
  if (at.kind === 'review') { const r = reviewQueue(s.boards).find((x) => x.task.id === at.id); return r ? visibleText(r.task.title) : undefined; }
  const x = s.approvals.find((y) => y.id === at.key);
  return x ? askTitle(x) : undefined;
}

const held = (p: Pick<PlaceProps, 'state' | 'host'>) => p.host.heldMessages ?? p.state.messages;

function useHomeLists(p: PlaceProps) {
  const { state, actions } = p;
  const needs = useMemo(() => needsQueue(state.approvals, state.fleet, actions.pairing?.cards), [state.approvals, state.fleet, actions.pairing?.cards]);
  const reviews = useReviews(state.boards);
  const messages = held(p);
  const unread = useMemo(() => unreadQueue(state.fleet, messages), [state.fleet, messages]);
  return { needs, reviews, unread };
}

export function HomeSecond(p: PlaceProps) {
  const { state, nav, actions } = p;
  const { needs, reviews, unread } = useHomeLists(p);
  const menuFor = useAgentMenu('row');
  const live = state.fleet.filter((a) => !a.closed);
  const machines = new Set(live.map((a) => a.machineId || a.machine)).size;
  const choose = (item: string) => nav.go('home', item);
  const waiting = needsCount(state) + (actions.pairing?.cards.length ?? 0);
  return <>
    <SideHead labelKey="home-title" />
    <div className="shell-list" data-home-queue="">
      {/* The icon's count (requests and agents that wait, an agent once), and the machines asking to join, which only this list shows. */}
      {/* Its head's "All" opens every request as a full card on one page (the maintainer's Q1, 2026-12-20, t-11691). */}
      {needs.length + (state.flowEnds ?? 0) > 0 && <ListGroup label={t('attention-title')} count={waiting} tone="needs"
        // The count is agents, the rows are requests: an agent that asked twice made them two numbers for one head (t-19180).
        note={state.approvals.length > 0 && state.approvals.length !== waiting ? t('home-needs-requests', { count: state.approvals.length }) : undefined}
        action={<button type="button" className="kit-btn kit-btn--ghost kit-btn--sm kit-group__action" data-home-needs-all=""
          aria-current={nav.item === HOME_NEEDS_ALL ? 'page' : undefined} aria-description={t('home-needs-all-label')} title={t('home-needs-all-label')}
          onClick={() => choose(HOME_NEEDS_ALL)}>{t('home-needs-all')}</button>} />}
      {needs.map((it) => {
        if (it.kind === 'approval') {
          // The asking agent's avatar (the bell when the window does not know it). Under the name: the machine (t-5394), then what the
          // agent wants, whole: it takes another line in a narrow list, and only a long machine name is cut, in its middle (t-15741).
          const x = it.approval;
          const a = it.agent;
          return <ListRow key={it.key} current={nav.item === homeNeedsItem(it.key)} onClick={() => choose(homeNeedsItem(it.key))} menu={a ? menuFor(a) : undefined}
            leading={a ? <StateAvatar agent={a} say /> : <Icon name="bell" className="size-4 text-needs-you" />}
            label={visible(x.agentName || x.machineName || x.action)}
            sub={<span className="flex min-w-0 items-baseline gap-1">
              <span className="min-w-0 whitespace-normal" data-home-wish="">{x.machineName && <><span className="inline-flex max-w-full align-bottom"><MiddleEllipsis name={x.machineName} /><span className="flex-none whitespace-pre"> ·</span></span>{' '}</>}{t(`office-asks-${askKind(x)}`)}</span>
              <AskTimes approval={x} className="shell-meta shrink-0" />
            </span>}
            meta={<span aria-hidden className="shell-dot shell-dot--needs" />} />;
        }
        if (it.kind === 'pair') {
          return <ListRow key={it.key} current={nav.item === homeNeedsItem(it.key)} onClick={() => choose(homeNeedsItem(it.key))}
            leading={<Icon name="machine" className="size-4 text-needs-you" />} label={<bdi>{peerText(it.card.name)}</bdi>} sub={t('pair-row-where')}
            meta={<span aria-hidden className="shell-dot shell-dot--needs" />} />;
        }
        // An agent that waits in its terminal: its row opens the agent, where the question is.
        const a = it.agent;
        return <ListRow key={it.key} onClick={() => actions.openAgent(a.id)} menu={menuFor(a)} leading={<StateAvatar agent={a} say />}
          label={visible(a.name)} sub={[a.machine, a.project].filter(Boolean).map((s) => visible(s as string)).join(' · ')} meta={<span aria-hidden className="shell-dot shell-dot--needs" />} />;
      })}
      {/* A flow's end, under the requests, so one that comes never moves them. */}
      <div className="grid gap-2 px-2 py-1 empty:hidden"><FlowEndCards /></div>
      {reviews.length > 0 && <ListGroup label={t('board-review-label')} count={reviews.length} />}
      {reviews.map((r) => <ListRow key={r.task.id} current={nav.item === homeReviewItem(r.task.id)} onClick={() => choose(homeReviewItem(r.task.id))}
        leading={<Icon name="check" className="size-4 text-muted" />} label={visibleText(r.task.title)}
        sub={[r.board.project, r.task.owner].filter(Boolean).map((s) => visible(s)).join(' · ')} />)}
      {/* Team chat's count, as its icon and the status bar say it; the rows are its rooms and conversations, the latest five. */}
      {unread.length > 0 && <ListGroup label={t('home-group-unread')} count={teamUnread(state.fleet)} />}
      {unread.slice(0, UNREAD_SHOWN).map((u) => <ListRow key={u.key} onClick={() => nav.go('chat', u.key)} leading={<Icon name="chat" className="size-4 text-muted" />}
        label={chatLabel({ ...state, messages: held(p) }, u.key) ?? u.key} sub={t('home-unread-count', { count: u.count })} />)}
      {unread.length > UNREAD_SHOWN && <button type="button" className="kit-btn kit-btn--ghost kit-btn--sm home-queue__more" data-home-unread-more=""
        onClick={() => nav.go('chat')}>{t('home-open-chat')}</button>}
      <ListRow overview current={nav.item === HOME_OVERVIEW || (nav.item === undefined && needs.length + (actions.pairing?.cards.length ?? 0) === 0)} onClick={() => choose(HOME_OVERVIEW)} leading={<Icon name="home" className="size-4 text-muted" />}
        label={t('home-overview')} sub={t('home-head-facts', { agents: live.length, machines })} />
    </div>
  </>;
}

/** A few of the agents at work under a request or a report (the mockup's "Working"), as cards (ADR-0024 Amendment D, move 4, t-12121):
 *  what each does now, its model · effort and how long it has worked; the list's last row, the Overview, has them all. */
function WorkingNow({ p }: { p: PlaceProps }) {
  const working = workingAgents(p.state.fleet);
  if (working.length === 0) return null;
  const stale = p.state.link !== 'live';
  const n = workingCounts(working);
  return <section className="home-working" aria-label={t('home-group-working')} data-home-working="">
    <ListGroup label={t('home-group-working')} count={n.working || undefined} action={n.away > 0 && <span className="text-xs font-normal text-muted" data-working-away="">{t('count-away', { count: n.away })}</span>} />
    <div className="fleet-grid fleet-grid--home fleet-grid--work">
      {/* Its menu's Close asks here, as the Overview's cards do. */}
      {working.slice(0, WORKING_SHOWN).map((a) => <Fragment key={a.id}><AgentTile agent={a} onOpen={p.actions.openAgent}
        context={{ group: 'project', now: p.state.now, stale, working: true }} /><CloseConfirm agent={a} where="row" /></Fragment>)}
    </div>
  </section>;
}

/** A report in Review, whole: who reported what, then the report with Accept and Return to Backlog (the Board's own, BoardReview). */
function ReviewDetail({ entry: { board, task } }: { entry: ReviewEntry }) {
  const editing = useContext(BoardEditContext);
  const writer = board.writer?.id;
  const cardApi = writer ? editing?.machine?.(writer) : editing;
  // ADR-0195: a report on a task that builds on one not accepted yet waits; which one is read from the task's details, as the Board does.
  const waits = waitsForReview(task.fields, cardApi);
  const read = cardApi?.read;
  // A dependency this board does not show (archived, or on another board) is not named: it may be done there.
  const statusOf = (id: string) => board.tasks.find((x) => x.taskId === id)?.status;
  const blockedBy = waits && read ? async () => (await read(board.projectId, task.taskId)).dependsOn?.find((id) => { const s = statusOf(id); return !!s && s !== 'done'; }) : undefined;
  return <>
    <MainHead lead={<Icon name="check" className="size-5 text-muted" />} title={visibleText(task.title)} facts={[board.project, task.owner].filter(Boolean).map((s) => visible(s)).join(' · ')}
      state={<span className="kit-tag">{t('board-review-label')}</span>} />
    <BoardReview key={(task.review.reportRevision ?? task.review.revision).toString()} projectId={board.projectId} taskId={task.taskId} review={task.review}
      writer={writer} frozen={board.frozen} waits={waits} blockedBy={blockedBy} flowKey={flowKey(board)} flowRun={task.flowRun} />
  </>;
}

/** t-16411 (the new look, slice 6; docs/ux/mockups/2026-12-new-look `home`): Home with something waiting is one page. Its head says the
 *  answer ("Three agents need you"), the requests stand under it as cards, each answered there exactly as on the "All" page (one shared
 *  guard; Allow only where `decidableInline` holds, else Review, which opens today's `needs/<key>` page; a start, a switch and a machine
 *  that joins keep their own forms), then Working now beside what is ready for review and the unread messages. Display only: no request
 *  gets a quicker way to Allow than it has today. */
function HomeAsks({ p, lists }: { p: PlaceProps; lists: ReturnType<typeof useHomeLists> }) {
  const { needs, reviews, unread } = lists;
  const { state, actions, nav } = p;
  const approvalIds = needs.flatMap(it => it.kind === 'approval' ? [it.approval.id] : []);
  const pairing = actions.pairing;
  const stale = state.link !== 'live';
  const listShown = useContext(SideShownContext);
  const giveKeys = useContext(GiveNotices).notices.map((n) => n.key);
  // The "All" page's guard, as one list: a card that moves or a request that comes starts every card's wait again (T44); so does what stands
  // above the cards and can push them down: the window's notice, a refused give, and the flows named in the facts line.
  // The relative position of a join can change even when no approval changes.
  const guard = useAnswerGuard(approvalIds, (status) => JSON.stringify([needs.map(it => {
    if (it.kind === 'approval') return [it.key, requestShown(it.approval, it.agent), status(it.approval.id)];
    if (it.kind === 'agent') return [it.key, it.agent.state];
    return it.key;
  }), state.notice ?? '', giveKeys, state.flowEnds ?? 0]), stale);
  const live = state.fleet.filter((a) => !a.closed);
  const machines = new Set(live.map((a) => a.machineId || a.machine)).size;
  // The title counts agents alone (needsCount without its flow ends); a flow that ended and a machine asking to join are named in the facts
  // line beside it, and with no agent waiting the title names what waits instead. The bars keep needsCount's number (agent-305).
  const agents = needsCount({ ...state, flowEnds: 0 });
  const flows = state.flowEnds ?? 0;
  const joins = actions.pairing?.cards.length ?? 0;
  // The page is drawn only with an agent waiting or a machine asking to join (HomeMain), so one of the two always names it.
  const title = agents > 0 ? t('home-asks-title', { count: agents }) : t('pair-section', { count: joins });
  const told = [flows > 0 && t('home-asks-flows', { count: flows }), joins > 0 && agents > 0 && t('pair-section', { count: joins })].filter(Boolean);
  // Working as the status bar says it, from the same function: an agent on a machine that is offline is not counted as working.
  const { working, away } = workingCounts(state.fleet);
  const goWorking = (e: { preventDefault: () => void }) => {
    e.preventDefault();
    // A jump, never a glide (reduced motion or not), and the focus goes to Working now's head, so a keyboard and a screen reader follow.
    const box = document.getElementById('home-working');
    const head = box?.querySelector<HTMLElement>('.home-working') ?? box;
    if (!head) return;
    head.tabIndex = -1;
    head.focus({ preventScroll: true });
    head.scrollIntoView({ block: 'start', behavior: 'instant' });
  };
  const resolve = actions.resolve;
  return <div className="shell-scroll home-asks-page" data-home-asks="">
    <header className="home-asks__head">
      <div className="min-w-0 grow">
        <h1 className="home-asks__title">{title}</h1>
        <p className="home-asks__facts">{t('home-head-facts', { agents: live.length, machines })}
          {/* agent-305's point 3: with many requests Working now falls under the fold, so its count stands here as a way down to it. */}
          {told.map((s) => <span key={s as string}> · {s}</span>)}
          {working + away > 0 && <> · <a className="home-asks__working" href="#home-working" onClick={goWorking}>{[working > 0 && t('shell-status-working', { count: working }), away > 0 && t('count-away', { count: away })].filter(Boolean).join(' · ')}</a></>}</p>
      </div>
      {actions.start && <Button variant="primary" onClick={() => actions.start?.()}><Icon name="plus" />{t('action-start-agent')}</Button>}
    </header>
    <div className="grid gap-2 empty:hidden" data-plugin-notice-needs="">
      {state.notice && <p role="alert" className="text-danger m-0">{state.notice}</p>}
      <GiveRefusedCards />
    </div>
    <div className="home-asks__cards" data-home-ask-cards="">
      {needs.map(it => {
        if (it.kind === 'pair') return pairing && <PairRequest key={it.key} inline guard={guard} request={it.card}
          offline={pairing.offline} trust={pairing.canTrust} onAnswer={(a, r, tr) => pairing.onAnswer(it.card, a, r, tr)} />;
        if (it.kind === 'approval') {
          const { approval: a, agent } = it;
          return <ApprovalCard key={it.key} approval={a} agent={agent} guard={guard} onOpen={agent ? () => actions.openAgent(agent.id) : undefined}
            onReview={() => nav.go('home', homeNeedsItem(a.id))} onResolve={resolve ? (ok, choice, always) => resolve(a, ok, choice, always) : undefined} />;
        }
        const a = it.agent;
        return <button key={it.key} type="button" className="home-asks__waiting" onClick={() => actions.openAgent(a.id)}>
          <StateAvatar agent={a} say /><span className="min-w-0 grow truncate font-medium">{visible(a.name)}</span><span className="kit-btn kit-btn--sm">{t('home-asks-open')}</span></button>;
      })}
    </div>
    {/* A flow's end stands in the side list when that is shown, here when it is folded, never in both (t-15686). */}
    {!listShown && <div className="grid gap-2 empty:hidden"><FlowEndCards /></div>}
    <div className="home-asks__below">
      <div className="min-w-0 scroll-mt-4" id="home-working"><WorkingNow p={p} /></div>
      <aside className="home-asks__side">
        {reviews.length > 0 && <section aria-label={t('board-review-label')}>
          <ListGroup label={t('board-review-label')} count={reviews.length} />
          {reviews.map((r) => <ListRow key={r.task.id} onClick={() => nav.go('home', homeReviewItem(r.task.id))}
            leading={<Icon name="check" className="size-4 text-muted" />} label={visibleText(r.task.title)}
            sub={[r.board.project, r.task.owner].filter(Boolean).map((s) => visible(s)).join(' · ')} />)}
        </section>}
        {unread.length > 0 && <section aria-label={t('home-group-unread')}>
          <ListGroup label={t('home-group-unread')} count={teamUnread(state.fleet)} />
          {unread.slice(0, UNREAD_SHOWN).map((u) => <ListRow key={u.key} onClick={() => nav.go('chat', u.key)} leading={<Icon name="chat" className="size-4 text-muted" />}
            label={chatLabel({ ...state, messages: held(p) }, u.key) ?? u.key} sub={t('home-unread-count', { count: u.count })} />)}
        </section>}
      </aside>
    </div>
  </div>;
}

export function HomeMain(p: PlaceProps) {
  const { state, actions, nav } = p;
  const lists = useHomeLists(p);
  const { needs, reviews } = lists;
  const listShown = useContext(SideShownContext);
  const endedAside = useContext(EndedInSideContext);
  const pick = (item: string | undefined) => {
    const at = parseHomeItem(item);
    const ask = at?.kind === 'needs' ? needs.find((x) => x.key === at.key && x.kind !== 'agent') : undefined;
    const report = at?.kind === 'review' ? reviews.find((r) => r.task.id === at.id) : undefined;
    return { ask, report, all: at?.kind === 'needs-all', shown: at?.kind === 'overview' || at?.kind === 'needs-all' || !!ask || !!report };
  };
  // With nothing chosen, or a choice that is gone (answered, decided), open on what runs out first, at once, and say so in the address
  // (replaced, not a step for Back: S2b). The overview the window falls back to is not written as a choice: the hub's lists come after the
  // first draw, and their first request must still open. The overview the person chose stays: a request that arrives is not pushed in
  // front of what they are reading. A choice the lists do not hold yet is not gone: a reload, Back after one, or a copied link draws before
  // the hub's lists, which have all come once the link is live (the snapshot holds the requests and boards, and the owner's join requests
  // come before the ping's answer), so the address is kept until then.
  const chosen = pick(nav.item);
  // t-16411: with nothing chosen, Home is the page of every request (HomeAsks); a choice that is gone (answered) falls back to it too.
  const { ask, report, all } = chosen.shown ? chosen : { ask: undefined, report: undefined, all: false };
  const listed = state.link === 'live' || nav.item === undefined;
  useEffect(() => { if (listed && !chosen.shown && nav.item !== undefined && nav.item !== HOME_OVERVIEW) nav.go('home', undefined, true); }, [listed, chosen.shown, nav]);
  const notices = <div className="grid gap-2 empty:hidden" data-plugin-notice-needs="">
    {state.notice && <p role="alert" className="text-danger m-0">{state.notice}</p>}
    <GiveRefusedCards />
  </div>;
  // Home's list has the flows' ends; with the list folded they stand here (under the request or the report), so none is off screen.
  const ends = !listShown && <div className="grid max-w-xl gap-2 p-3 empty:hidden"><FlowEndCards /></div>;
  // Every request, join and waiting agent at once as full cards, the side panel's Needs you list with its shared answer guard (T44); a
  // card's Review opens that request alone. It stays when the last one is answered: then it says all is calm.
  if (all) return <div className="shell-scroll" data-home-needs-page="">
    <MainHead title={t('attention-title')} facts={t('home-needs-all-facts')} />
    <Details tab="needs" fleet={state.fleet} machines={state.machines} now={state.now} pairing={actions.pairing} attention={state.attention} approvals={state.approvals}
      notice={state.notice} changed={state.changed} boards={state.boards} messages={state.messages} usage={state.usage} projects={state.projects} onOpen={actions.openAgent}
      onResolve={actions.resolve} stale={state.link !== 'live'} onRequest={(id) => nav.go('home', homeNeedsItem(id))} />
  </div>;
  if (ask?.kind === 'approval') {
    const agent = ask.agent;
    const resolve = actions.resolve;
    return <div className="shell-scroll">
      {notices}
      {/* Keyed by the request: another one shown is a new card, whose dwell starts again (T44). */}
      <NeedsRequest key={ask.approval.id} approval={ask.approval} agent={agent} project={agent?.project} stale={state.link !== 'live'} onOpen={agent ? () => actions.openAgent(agent.id) : undefined}
        onResolve={resolve ? (ok, choice, always) => resolve(ask.approval, ok, choice, always) : undefined} />
      {ends}
      <WorkingNow p={p} />
    </div>;
  }
  if (ask?.kind === 'pair') {
    const pairing = actions.pairing;
    return <div className="shell-scroll">
      {notices}
      {pairing && <PairRequest key={ask.card.id} inline wide request={ask.card} offline={pairing.offline} trust={pairing.canTrust} onAnswer={(a, r, tr) => pairing.onAnswer(ask.card, a, r, tr)} />}
      {ends}
      <WorkingNow p={p} />
    </div>;
  }
  if (report) return <div className="shell-scroll">{notices}<ReviewDetail key={report.task.id} entry={report} />{ends}<WorkingNow p={p} /></div>;
  if (nav.item !== HOME_OVERVIEW && needs.length + (actions.pairing?.cards.length ?? 0) > 0) return <HomeAsks p={p} lists={lists} />;
  // The Overview: today's Home, the agents by state, without its request card (the list above shows what needs you). While that list is
  // open beside it, it starts at Working and its head's "N need you" opens the first request (the maintainer's (b), 2026-12-20); with
  // the list folded, its "Needs you" group is back, so a waiting agent is never off screen.
  const first = needs[0];
  const openFirst = first ? () => (first.kind === 'agent' ? actions.openAgent(first.agent.id) : nav.go('home', homeNeedsItem(first.key))) : undefined;
  return <div className="min-h-0 flex-1 overflow-y-auto">
    {notices}
    {ends}
    <FleetConsole fleet={state.fleet} machines={state.machines} approvals={state.approvals} usage={state.usage} link={state.link} now={state.now} onOpen={actions.openFromHome} onStart={actions.start} onResolve={actions.resolve}
      onRetry={actions.retry} pairing={actions.pairing} guest={state.guest} watching={state.watching} framed queue={false} listed={listShown} endedAside={endedAside} onNeeds={openFirst} />
  </div>;
}
