import { InitialConnection } from '../net/agentLife';
import { StateAvatar } from './StateAvatar';
import { useContext, useEffect, useRef, type KeyboardEvent as ReactKeyboardEvent } from 'react';
import { AgentFigures } from './AgentFigures';
import { FlowEndCards, useFlowEndCount } from './FlowEndCard';
import { GiveNotices, GiveRefusedCards, useGiveNoticeCount } from './GiveRefusedCard';
import { needsPanel } from '../net/needsPanel';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { MissingProjects } from './MissingProjects';
import { HeldTooLong } from './HeldTooLong';
import { visible } from '../net/hidden';
import type { UsageSummary } from '../net/usage';
import { hasUsage } from '../net/usageView';
import { SideUsage } from '../shell/places/usage';
import { ClipboardPanel } from './ClipboardPanel';
import type { ApprovalModel, BoardModel, MachineModel, MessageModel, ProjectCost } from '../net/view';
import { ApprovalCard } from './ApprovalCard';
import { requestShown, useAnswerGuard, type AnswerResult } from './useAnswerGuard';
import type { StartChoice } from './StartApproval';
import { EmptyState } from './EmptyState';
import { Icon } from './Icon';
import { MiddleEllipsis } from './MiddleEllipsis';
import { SharedBoards } from './SharedBoards';
import { isProjectRemoved, useProjectList } from '../net/projectList';
import { ReviewsWait, useReviews } from './ReviewsWait';
import { StateBadge } from './StateBadge';
import { ChannelNotices, TeamChat } from './TeamChat';
import { TeamChatComposer } from './TeamChatComposer';

import { PairCards, type PairingUi } from './Pairing';
import type { DiffSource } from '../net/diff';
import { ChangeFilesDisclosure } from './ChangeFilesDisclosure';
import { pathParts } from '../net/paneTools';
import { badgeText, railItems, railLabel, resolveTab, type RailTab } from './rail';
import { useCommands } from '../keys/registry';
import { ariaKey, shownKey, useKeymap } from '../keys/view';
import { useSelectionSlide } from './kit/useSelectionSlide';
import { ListGroup, ListRow, stateTone } from './kit';
import { endedWithError } from '../model';
import { homeGroups } from '../net/fleet';

type Tab = RailTab;

// The right panel: an icon rail that is always there (it stays visible at every width) and the subject it opens beside it, one at a
// time (at most two panels are ever visible, visual-language.md). On a wide window the subject sits in the layout; from 700 px up to
// that it takes its own room and pushes the content aside, so it never covers a terminal (t-1149); below 700 px it is a drawer over the
// content, so the rail never clips (app.css).
export function Inspector({ figuresOf, fleet = [], machines, now = Date.now(), attention, approvals, notice, changed, boards, messages, heldMessages, usage, projects, onOpen, onResolve, stale, onReview, onRequest, onPane, open, onOpenChange, quiet, onTabsAsked, tab, onTab, pairing, foldedNote, calm, without }: {
  // t-4267: what the Needs you tab says when it lists nothing because the main area shows what needs you ("Nothing else waits.").
  calm?: string;
  // The agent whose figures stand under what waits: the focused pane's, while the panes are on screen (t-15766).
  figuresOf?: AgentTileModel;
  fleet?: readonly AgentTileModel[];
  // The machines the person can see, for Usage's glance at each one's CPU, memory and disk.
  machines?: readonly MachineModel[];
  now?: number;
  attention: readonly AgentTileModel[];
  approvals: readonly ApprovalModel[];
  notice?: string;
  changed: readonly AgentTileModel[];
  boards: readonly BoardModel[];
  messages: readonly MessageModel[];
  // t-10620: the messages the window holds (up to HELD_MESSAGES), for the Team chat tab's list; the rail's count stays on `messages`.
  heldMessages?: readonly MessageModel[];
  usage?: UsageSummary;
  projects?: readonly ProjectCost[];
  onOpen: (id: string) => void;
  // Left out in a viewer's window (ADR-0106): the requests are shown read-only.
  onResolve?: (a: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => AnswerResult;
  // The link is not live: no request can be answered here (T44: the dwell starts again when it is back).
  stale?: boolean;
  onReview?: (id: string) => void;
  // t-4475: Review on a request the side card cannot show whole: that request on Needs you's page (the shell). Without it, the agent.
  onRequest?: (approvalId: string) => void;
  // Open an agent's changes as a pane of the window, beside what is there.
  onPane?: (id: string) => void;
  // Whether the subject is shown beside the rail (remembered per device by the window), and which one.
  open: boolean;
  onOpenChange: (open: boolean) => void;
  // t-4132: why the panel is folded to its rail though the person left it open (the window gave the panes room); said on the rail's
  // open button, in its tooltip and to a screen reader.
  foldedNote?: string;
  tab: RailTab;
  // `remember` false: the window moved there by itself (something needs you), so the subject this device chose stays the saved one.
  onTab: (tab: RailTab, remember?: boolean) => void;
  // ADR-0065: machines asking to join, answered in their full cards here.
  pairing?: PairingUi;
  // t-5470: the subject the main area already is (Needs you on its own place), left out of the tabs; the saved choice is not changed.
  without?: RailTab;
  // ADR-0024 Amendment D, move 2: Home draws the open sidebar as a quiet column (its Changes, and its agents that finished or failed)
  // with no tab strip; a subject's key or rail button asks for the tabs (`onTabsAsked`), and the top bar's panel icon walks the steps.
  quiet?: boolean;
  onTabsAsked?: () => void;
}) {
  // ADR-0155 Amendment B: a give that waits for the owner's OK to type is one more thing that needs the person.
  const gives = useGiveNoticeCount() + useFlowEndCount();
  const needs = attention.length + approvals.filter((x) => !attention.some((a) => a.id === x.agentId)).length + (pairing?.cards.length ?? 0) + gives;
  // Usage is offered once there is something to measure or any machine is known: its glance at each machine is always at hand.
  const items = railItems({ needs, changed: changed.length, messages: messages.length, hasUsage: hasUsage(fleet) || (machines?.length ?? 0) > 0 }).filter((x) => x.id !== without);
  const active = resolveTab(tab, items);
  const label = t(items.find((x) => x.id === active)?.labelKey ?? 'attention-title');
  // Closing returns focus to the rail icon (the drawer is where focus went when it opened); opening by the person puts focus in the panel.
  const panel = useRef<HTMLElement>(null);
  const focusPanel = useRef(false);
  // In the tab form the tab unmounts with the panel: focus goes to its icon on the rail once that is drawn.
  // The timer can run late: a person who went on to a terminal or a field meanwhile keeps the focus there.
  const close = () => {
    const from = document.activeElement;
    onOpenChange(false);
    setTimeout(() => {
      const at = document.activeElement;
      if (!at || at === document.body || at === from) document.getElementById(`rail-${active}`)?.focus();
    }, 0);
  };
  // From the quiet column (or folded on Home) a subject asks for the tabs: it opens that subject, never folds the column.
  const press = (id: RailTab) => { if (open && !quiet && id === active) close(); else { focusPanel.current = true; onTab(id); onOpenChange(true); onTabsAsked?.(); } };
  useEffect(() => { if (open && focusPanel.current) panel.current?.focus(); focusPanel.current = false; }, [open, active]);
  // Something new that needs the user wins over a subject that is quietly open; one that goes away does not pull the user back.
  const seen = useRef(needs);
  useEffect(() => { if (needs > seen.current && without !== 'needs') onTab('needs', false); seen.current = needs; }, [needs]); // eslint-disable-line react-hooks/exhaustive-deps
  const rail = useRef<HTMLElement>(null);
  // The selection slide (ADR-0024 Amendment B): choosing another tab moves its tint there; opening or folding the panel does not slide.
  useSelectionSlide(rail, ".rail__btn[aria-selected='true']", open ? active : undefined, 'rail__ghost');
  // The side panel's commands (docs/ux/keybindings.md): Alt+Shift+1 to 6 by default open the subject at that place of the rail; the
  // same key again closes the panel.
  // A key keeps its subject (its `slot`) when a tab is left out (S5, agent-272: shifting keys confused people).
  useCommands(Object.fromEntries(Array.from({ length: 6 }, (_, i) => {
    const item = items.find((x) => x.slot === i + 1);
    return [`side.place-${i + 1}`, { run: () => { if (item) press(item.id); }, available: !!item, label: item ? t('keys-cmd-side-named', { name: t(item.labelKey) }) : undefined }];
  })));
  const keymap = useKeymap();
  // The arrow keys walk the rail (a vertical tab list: Up and Down, Home and End; the tab form's row: the inline arrows); Escape closes
  // the drawer and returns to its icon.
  const across = open;
  // One subject only (the shell's sidebar on the Needs you place, S5): the header already names it, so the open panel has no tab row and
  // is named by its header; the closed rail keeps its icon, and its key still works.
  const tabRow = across && items.length > 1;
  const railKey = (e: ReactKeyboardEvent<HTMLElement>) => {
    const list = [...(rail.current?.querySelectorAll<HTMLElement>('[role=tab]') ?? [])];
    const at = list.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'Escape' && open) { e.preventDefault(); e.stopPropagation(); close(); return; }
    const rtl = document.dir === 'rtl';
    const next = across ? (rtl ? 'ArrowLeft' : 'ArrowRight') : 'ArrowDown';
    const back = across ? (rtl ? 'ArrowRight' : 'ArrowLeft') : 'ArrowUp';
    const to = e.key === next ? (at + 1) % list.length : e.key === back ? (at - 1 + list.length) % list.length : e.key === 'Home' ? 0 : e.key === 'End' ? list.length - 1 : undefined;
    if (to !== undefined) { e.preventDefault(); list[to]?.focus(); }
  };
  // One subject's tab, on the rail or in the tab form's row: its name and count, its key, the subject open or not.
  const tabButton = (x: (typeof items)[number]) => {
    const text = t(x.labelKey);
    const selected = open && active === x.id;
    const count = x.badge ? ` (${x.badge})` : '';
    const key = shownKey(keymap, `side.place-${x.slot}`);
    return <button key={x.id} id={`rail-${x.id}`} type="button" role="tab" aria-selected={selected} aria-controls={selected ? 'inspector-panel' : undefined} aria-label={railLabel(text, x.badge)}
      aria-keyshortcuts={ariaKey(keymap, `side.place-${x.slot}`)} tabIndex={selected || (!open && active === x.id) ? 0 : -1} data-tip={key ? `${text}${count} · ${key}` : `${text}${count}`}
      className="rail__btn" onClick={() => press(x.id)}>
      <Icon name={x.icon} className="size-[1.125rem]" />
      {!!x.badge && <span aria-hidden className={`rail__badge${x.alert ? ' rail__badge--alert' : ''}`}>{badgeText(x.badge)}</span>}
    </button>;
  };

  const shownQuiet = open && !!quiet;
  return <aside className={`inspector inspector--tabs${shownQuiet ? ' inspector--quiet' : ''}`} aria-label={t('console-activity')} data-open={open}>
    {shownQuiet && <section ref={panel} tabIndex={-1} className="inspector__panel" id="inspector-panel" role="region" aria-label={t('console-activity')} data-home-quiet=""
      onKeyDown={(e) => { if (e.key === 'Escape' && e.currentTarget.contains(e.target as Node)) { e.stopPropagation(); close(); } }}>
      <QuietColumn fleet={fleet} changed={changed} onOpen={onOpen} onReview={onReview} onPane={onPane} />
    </section>}
    {open && !quiet && <section ref={panel} tabIndex={-1} className="inspector__panel" id="inspector-panel" role={across && !tabRow ? 'region' : 'tabpanel'} aria-labelledby={across && !tabRow ? 'inspector-title' : `rail-${active}`}
      onKeyDown={(e) => { if (e.key === 'Escape' && e.currentTarget.contains(e.target as Node)) { e.stopPropagation(); close(); } }}>
      <div className="flex h-10 flex-none items-center justify-between gap-2 border-b border-edge ps-3 pe-1">
        <h2 id="inspector-title" className="panel-title">{label}</h2>
        <button type="button" className="ide-iconbtn" onClick={close} aria-label={t('ide-hide-panel')} title={t('ide-hide-panel')}><Icon name="close" /></button>
      </div>
      {tabRow && <nav ref={rail} className="inspector__tabs" role="tablist" aria-orientation="horizontal" aria-label={t('ide-details')} onKeyDown={railKey}>
        {items.map(tabButton)}
      </nav>}
      <div className="min-h-0 flex-1 overflow-y-auto p-3">
        <Details sayReviews tab={active} fleet={fleet} machines={machines} now={now} pairing={pairing} attention={attention} approvals={approvals} notice={notice} changed={changed} boards={boards} messages={heldMessages ?? messages} usage={usage} projects={projects} onOpen={onOpen} onResolve={onResolve} stale={stale} onReview={onReview} onRequest={onRequest} onPane={onPane} calm={calm} />
        {active === 'needs' && figuresOf && <AgentFigures agent={figuresOf} now={now} />}
      </div>
    </section>}
    {!across && <div className="rail-frame">
      <nav ref={rail} className="rail" role="tablist" aria-orientation="vertical" aria-label={t('ide-details')} onKeyDown={railKey}>
        {items.map(tabButton)}
      </nav>
      <span className="flex-1" />
      <button type="button" className="rail__btn" onClick={() => onOpenChange(!open)} aria-expanded={open} aria-controls={open ? 'inspector-panel' : undefined}
        aria-label={t(open ? 'ide-hide-panel' : 'ide-show-details')} data-tip={!open && foldedNote ? `${t('ide-show-details')} · ${foldedNote}` : t(open ? 'ide-hide-panel' : 'ide-show-details')}
        aria-description={!open && foldedNote ? foldedNote : undefined} data-folded-for-room={!open && foldedNote ? '' : undefined}>
        <Icon name="panelRight" className="size-[1.125rem]" />
      </button>
    </div>}
  </aside>;
}

// One subject of the details, on its own: the Inspector's tabs and the layout's panels (ADR-0068) draw the same thing.
export type DetailsTab = Tab;
export function Details({ sayReviews, tab, fleet = [], machines, now = Date.now(), attention, approvals, notice, changed, boards, messages, usage, projects, onOpen, onResolve, stale, onReview, onRequest, onPane, loadChanges, pairing, calm }: {
  calm?: string;
  /** t-17060: one line for the reports that wait in Review (the side panel). */
  sayReviews?: boolean;
  tab: Tab;
  fleet?: readonly AgentTileModel[];
  machines?: readonly MachineModel[];
  now?: number;
  attention: readonly AgentTileModel[];
  approvals: readonly ApprovalModel[];
  notice?: string;
  changed: readonly AgentTileModel[];
  boards: readonly BoardModel[];
  messages: readonly MessageModel[];
  usage?: UsageSummary;
  projects?: readonly ProjectCost[];
  onOpen: (id: string) => void;
  // Left out in a viewer's window (ADR-0106): the requests are shown read-only.
  onResolve?: (a: ApprovalModel, approved: boolean, choice?: StartChoice, always?: boolean) => AnswerResult;
  // The link is not live: no request can be answered here (T44: the dwell starts again when it is back).
  stale?: boolean;
  onReview?: (id: string) => void;
  // t-4475: Review on a request the side card cannot show whole: that request on Needs you's page (the shell). Without it, the agent.
  onRequest?: (approvalId: string) => void;
  onPane?: (id: string) => void;
  loadChanges?: (agent: AgentTileModel) => Promise<DiffSource>;
  pairing?: PairingUi;
}) {
  const gives = useGiveNoticeCount() + useFlowEndCount();
  const needs = attention.length + approvals.filter((x) => !attention.some((a) => a.id === x.agentId)).length + (pairing?.cards.length ?? 0) + gives;
  // Home lists the reviews itself, so only the side panel asks for the line; with `calm` set the main area shows Needs you already.
  const waiting = useReviews(boards);
  const reviews = sayReviews && calm === undefined ? waiting : [];
  // While this list is on screen the attention toast is hidden: it would be a third copy of what is here.
  useEffect(() => (tab === 'needs' ? needsPanel.show() : undefined), [tab]);
  const initial = useContext(InitialConnection);
  const notices = useContext(ChannelNotices);
  // t-10620 (ADR-0157): the projects listed here are the person's list, as Board's: a project removed from it is not offered again.
  const list = useProjectList();
  const kept = boards.filter((b) => !isProjectRemoved(list, b.projectId));
  // An agent is listed once: by its request's card when it has one (the card opens the agent: a start's and a switch's too, redesign PR 5),
  // else by its row (it waits in its terminal). A switch's card of a shape this window does not understand can be dismissed here, so its
  // agent keeps its row.
  const carded = (id: string) => approvals.some((x) => x.agentId === id && !x.skipUnknown);
  const agentOf = (id: string) => fleet.find((a) => a.id === id) ?? attention.find((a) => a.id === id);
  // T44 (`useAnswerGuard`, as Home's queue): the cards' answers do nothing for a short dwell after anything on this list moved or changed
  // (the rows, the notice and the machines asking to join above the cards; a card's request, agent and status), after the person came
  // back and after the link came back; a request is answered once.
  // ADR-0155 Amendment B: the notices sit under the requests, so one appearing never moves an answer; still, a change to them restarts
  // the dwell as any change to this list does (T44).
  const giveKeys = useContext(GiveNotices).notices.map((n) => n.key);
  const guard = useAnswerGuard(approvals.map((a) => a.id), (status) => JSON.stringify([tab, attention.filter((a) => !carded(a.id)).map((a) => [a.id, a.name, a.state]), notice ?? '',
    pairing?.cards.map((c) => c.id) ?? [], approvals.map((a) => [requestShown(a, agentOf(a.agentId)), status(a.id)]), giveKeys]), !!stale);
  // A local clipboard and requests already received can be used before the first fleet view.
  const showingNeeds = tab === 'needs';
  if (initial && tab !== 'clipboard' && !(showingNeeds && needs > 0)) return null;
  return <>
    {showingNeeds && <div className="grid gap-2" data-plugin-notice-needs="">
        {stale ? <p className="muted">{t('fleet-offline-title')}</p>
          : needs === 0 && reviews.length === 0 && <p className="muted">{calm ?? t('attention-empty')}</p>}
        {attention.filter((a) => !carded(a.id)).map(a => <button key={a.id} type="button" className="ide-row justify-between border border-needs-you/60 px-3 py-2" onClick={() => onOpen(a.id)}><span className="min-w-0 font-medium"><MiddleEllipsis name={a.name} /></span><StateBadge state={a.state} /></button>)}
        {notice && <p role="alert" className="text-danger">{notice}</p>}
        {pairing && <PairCards ui={pairing} guard={guard} />}
        {approvals.map(a => { const agent = agentOf(a.agentId); return <ApprovalCard key={a.id} approval={a} agent={agent} guard={guard} onOpen={agent ? () => onOpen(agent.id) : undefined}
          onReview={onRequest ? () => onRequest(a.id) : undefined} onResolve={onResolve ? (ok, choice, always) => onResolve(a, ok, choice, always) : undefined} twoLines />; })}
        <GiveRefusedCards />
        <FlowEndCards />
        <ReviewsWait reviews={reviews} stale={stale} />
      </div>}
    {tab === 'changes' && (changed.length === 0 ? <EmptyState icon="check" title={t('empty-changes-title')} hint={t('empty-changes-hint')} /> : <ul className="m-0 grid grid-cols-1 list-none gap-1 p-0" data-changes-list="">
        {changed.map(a => <li key={a.id} className="min-w-0">
          <div className="flex items-center gap-1">
            <button type="button" className="ide-row min-w-0 flex-1 flex-wrap justify-between gap-x-3 gap-y-1 py-1.5" onClick={() => (onReview ? onReview(a.id) : onOpen(a.id))} title={`${visible(a.workspace)} · ${visible(a.machine)}`}>
              <ChangesRowText a={a} />
              {/* t-6579: what the folder kept too long gets a line of its own under the row, where it may wrap: beside the count it pushed the
                  name out of a narrow sidebar and ran under the open-beside button. */}
              {a.heldTooLong && <span className="flex min-w-0 basis-full"><HeldTooLong agent={a} className="kit-tag h-auto max-w-full whitespace-normal py-0.5 text-start" /></span>}
            </button>
            {onPane && <button type="button" className="ide-iconbtn flex-none" onClick={() => onPane(a.id)} aria-label={t('pane-open-beside-named', { name: visible(a.shared ? a.workspace : a.name) })} title={t('pane-open-changes')}><Icon name="splitRight" /></button>}
          </div>
          {loadChanges && a.workspaceRef && <ChangeFilesDisclosure key={`${a.workspaceRef.node}/${a.workspaceRef.id}`} agent={a} load={loadChanges} />}
        </li>)}
      </ul>)}
    {tab === 'board' && kept.length > 0 && <SharedBoards boards={kept} menus={fleet} />}
    {tab === 'board' && <MissingProjects machines={machines ?? []} below={kept.length > 0} />}
    {/* t-10620: the composer leads, over the list it adds to (newest first), so what was just sent shows under it. */}
    {tab === 'messages' && <div className="side-compose"><TeamChatComposer messages={messages} fleet={fleet} /></div>}
    {tab === 'messages' && (messages.length === 0 && notices.length === 0 ? <EmptyState icon="chat" title={t('empty-messages-title')} hint={t('empty-messages-hint')} /> : <TeamChat messages={messages} notices={notices} fleet={fleet} now={now} />)}
    {tab === 'clipboard' && <ClipboardPanel now={now} />}
    {tab === 'usage' && <SideUsage fleet={fleet} machines={machines ?? []} />}
    {tab === 'board' && kept.length === 0 && !machines?.some((m) => m.missingProjects?.length) && <EmptyState icon="folder" title={t('empty-board-title')} hint={t('empty-board-hint')} />}
  </>;
}

// ADR-0024 Amendment D, move 2: Home's quiet column. Its Changes (the Changes subject's own list) and its agents that finished or failed
// (Home's "Finished or failed" group, which the main area leaves out while this is drawn: shell/homeSide.ts), each under a quiet head with
// its count, no tab strip and no close button: the top bar's panel icon walks Home's steps. A row opens its agent.
function QuietColumn({ fleet, changed, onOpen, onReview, onPane }: {
  fleet: readonly AgentTileModel[]; changed: readonly AgentTileModel[]; onOpen: (id: string) => void; onReview?: (id: string) => void; onPane?: (id: string) => void;
}) {
  if (useContext(InitialConnection)) return null;
  const ended = homeGroups(fleet).find((g) => g.key === 'ended')?.agents ?? [];
  return <div className="min-h-0 flex-1 overflow-y-auto p-3 grid content-start gap-4">
    <section aria-label={t('ide-tab-changes')} data-home-quiet-changes="">
      <ListGroup label={t('ide-tab-changes')} count={changed.length} />
      <Details tab="changes" fleet={fleet} attention={[]} approvals={[]} changed={changed} boards={[]} messages={[]} onOpen={onOpen} onReview={onReview} onPane={onPane} />
    </section>
    {ended.length > 0 && <section aria-label={t('home-group-ended')} data-home-quiet-ended="">
      <ListGroup label={t('home-group-ended')} count={ended.length} />
      <div className="shell-list">{ended.map((a) => {
        const failed = endedWithError(a);
        const tone = failed ? 'danger' : stateTone(a.state);
        return <ListRow key={a.id} leading={<StateAvatar agent={a} />} label={visible(a.name)} onClick={() => onOpen(a.id)}
          sub={<>{a.project && <>{visible(a.project)} · </>}<span className={`kit-word kit-tone-${tone}`}>{t(failed ? 'fleet-failed' : `state-${a.state}`)}</span></>} />;
      })}</div>
    </section>}
  </div>;
}

// A Changes row's two lines (t-5389, UI round 9): the title is what a person names the change by, never a file-system path: a shared
// folder's project (else the folder's own name) with its branch, or the agent whose own folder it is. The second line starts with the
// machine, so it stays in view however narrow the panel, then "Shared folder" or the agent's branch, then the path cut in the middle
// (the row's tooltip has it whole).
function ChangesRowText({ a }: { a: AgentTileModel }) {
  const title = a.shared ? visible(a.project || pathParts(a.workspace).name.replace(/^[\\/]/, '')) : visible(a.name);
  const lead = [visible(a.machine), a.shared ? t('changes-shared') : a.branch && visible(a.branch)].filter(Boolean).join(' · ');
  // Keep the count beside the heading so the path can use the full row, even above a held-work notice.
  return <span className="min-w-0 basis-full">
    <span className="changes-row__head flex items-center justify-between gap-3">
      <span className="changes-row__name flex min-w-0 items-baseline gap-1.5"><b className="truncate font-medium">{title}</b>{a.shared && a.branch && <span className="truncate text-xs text-muted">{visible(a.branch)}</span>}</span>
      <span className="kit-tag flex-none">{t('changes-files', { count: a.filesChanged ?? 0 })}</span>
    </span>
    <span className="flex min-w-0 flex-wrap text-xs text-muted"><span className="max-w-full flex-none truncate whitespace-pre">{`${lead} · `}</span><FolderPath path={visible(a.workspace)} /></span>
  </span>;
}

// A shared folder's path in its row, cut in the middle: what leads to the folder gives way first, so the folder's name stays in view
// (the row's tooltip has the whole path, and assistive tech reads it whole: the text is all there). A path reads left to right, also
// in a right-to-left language, so its parts keep their order.
function FolderPath({ path }: { path: string }) {
  const { dir, name } = pathParts(path);
  return <span dir="ltr" className="flex min-w-0 grow basis-16"><span className="min-w-0 truncate">{dir}</span><span className="max-w-full flex-none truncate">{name}</span></span>;
}
