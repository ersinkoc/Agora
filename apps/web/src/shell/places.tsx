// The shell's places, in the icon bar's order (t-3703; docs/ux/mockups/2026-12-shell). Each main area reuses today's panel for its
// subject: Home is the fleet console, Needs you / Board / Team chat / Changes the side panel's views, Agents the window's panes, Office
// the map's 3D Office. Usage and Settings are agent-199's (places/usage, places/settings).
import { SideHead } from './sideHead';
import { useGiveNoticeCount } from '../components/GiveRefusedCard';
import { MainHead } from './mainHead';
import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { getLanguage, t } from '../i18n';
import { Details } from '../components/Inspector';
import { AskTimes } from '../components/AskTimes';
import { BoardRecovery } from '../components/BoardRecover';
import { BoardColumns } from '../components/BoardView';
import { takeOpenTask, useOpenTaskAsk, usePendingOpenTask } from '../components/boardQuery';
import { EmptyState } from '../components/EmptyState';
import { Icon } from '../components/Icon';
import { AgentAvatar, DetailTabs, ListGroup, ListRow, SegmentedControl } from '../components/kit';
import { agentKindOf } from '../net/fleet';
import { needsAttention } from '../model';
import { askKind, askTitle } from '../components/ApprovalRequest';
import { NeedsRequest } from './NeedsRequest';
import { useGroupBy } from '../net/fleetPrefs';
import { FleetConsole } from '../components/FleetConsole';
import type { PanelState } from '../layout/panels';
import { settingsPlace } from './places/settings';
import { usagePlace } from './places/usage';
import { machinesPlace } from './MachinesPlace';
import { chatPlace } from './ChatPlace';
import { LoadingList, LoadingPane, waitingForFleet } from './LoadingShape';
import { ALL_BOARDS, type Crumb, type Place, type PlaceProps } from './place';
import { visible } from '../net/hidden';
import { foldProjectId, sameProject } from '../terminal/typingGrant';
import { BoardAddTask, BoardFilters, BoardProjectPage, Two, openBoardPage, useBoardPage, type BoardPage } from './boardProject';
import { projectTabWord, useProjectTabs } from './projectViews';
import { ProjectOverview, agentsOfProject, projectNeeds, reviewOf } from './projectOverview';
import { boardKey, projectBoard } from '../net/view';
import { isProjectRemoved, isQuietProject, projectListEntry, putBackProject, runningInProject, useProjectList } from '../net/projectList';
import { useProjectColourOf } from '../net/projectColour';
import { pinnedFirst, projectRowActions, useProjectMenu, useProjectRemoval } from '../components/SidebarProjects';
import { Menu } from '../layout/Menu';
import { contextMenu } from '../layout/ContextMenu';
import { useAgentMenu } from '../components/agentMenu';
import { machineRowMenu } from '../components/NetworkView';
import { offlineWord } from '../components/JoinAgain';

// What needs you: every request, and every agent that waits without one (the same count as the window's status line).
export function needsCount(s: Pick<PanelState, 'approvals' | 'fleet'>): number {
  const attention = needsAttention([...s.fleet]);
  return attention.length + s.approvals.filter((x) => !attention.some((a) => a.id === x.agentId)).length;
}

const running = (s: PanelState) => s.fleet.filter((a) => !a.closed).length;
const doing = (s: PanelState) => s.boards.reduce((n, b) => n + (b.writer ? 0 : b.tasks.filter((x) => x.status === 'claimed').length), 0);

// The second area's head, with the button that folds it away (sideHead.tsx).
const SideTitle = SideHead;

/** An empty place's second area (docs/ux/shell-chrome.md): its calm line and one hint, muted, at the top; it never collapses, so the main
 *  area does not jump when something arrives. */
function SideCalm({ line, hint }: { line: string; hint: string }) {
  return <div className="shell-calm" role="status"><p>{line}</p><p>{hint}</p></div>;
}

function Group({ label, count }: { label: string; count?: React.ReactNode }) {
  return <div className="shell-group"><span>{label}</span>{count !== undefined && <span className="shell-group__count">{count}</span>}</div>;
}

/** A project row with its ⋯ at the end (t-5494): the menu the Agents list gives a project (Pin, Colour, Plan limits…, Remove from list). */
function ProjectRow({ id, name, colourOf, onRemove, children }: { id: string; name: string; colourOf: (id: string) => ReturnType<ReturnType<typeof useProjectColourOf>>; onRemove: (row: { key: string; name: string }) => void; children: ReactNode }) {
  const list = useProjectList();
  const pinned = !!projectListEntry(list, id)?.pinned;
  const label = t('project-actions', { name: visible(name) });
  const { own, dialog } = useProjectMenu({ key: id, name, pinned }, colourOf(id), () => onRemove({ key: id, name }));
  // t-5511: a right click on the row (or the Menu key on it) opens the same items as its ⋯.
  return <div className="group relative" data-shell-project={id} {...contextMenu(label, () => own)}>
    {children}
    {own.length > 0 && <span className={projectRowActions} data-group-actions>
      <Menu label={label} items={own} className="ide-iconbtn size-6"><Icon name="more" className="size-3.5" /></Menu>
    </span>}
    {dialog}
  </div>;
}
/** How many agents run in a project, for Remove from list's question. */
const runningIn = runningInProject;

/** A project's name as Home shows it (t-3963): the name its first open agent gives it. A project's folder can be named differently on each
 *  machine ("webshop", "desk-webshop"), so the Board takes this name too, and a project without an open agent keeps its board's. */
export function projectNames(fleet: PanelState['fleet']): Map<string, string> {
  const names = new Map<string, string>();
  for (const a of fleet) {
    if (a.closed || !a.projectId || !a.project) continue;
    const key = foldProjectId(a.projectId);
    if (!names.has(key)) names.set(key, a.project);
  }
  return names;
}
// The boards with the names Home gives their projects.
function namedBoards(s: Pick<PanelState, 'fleet' | 'boards'>): PanelState['boards'] {
  const names = projectNames(s.fleet);
  return s.boards.map((b) => { const name = names.get(foldProjectId(b.projectId)); return name && name !== b.project ? { ...b, project: name } : b; });
}

// The projects the fleet has agents in: name, agents, machines, and how many of them need you.
function useProjects(state: PanelState) {
  return useMemo(() => {
    const names = projectNames(state.fleet);
    const m = new Map<string, { id: string; name: string; agents: number; machines: Set<string>; needs: number }>();
    for (const a of state.fleet) {
      if (a.closed || !a.projectId) continue;
      const key = foldProjectId(a.projectId);
      const p = m.get(key) ?? { id: a.projectId, name: names.get(key) ?? a.projectId, agents: 0, machines: new Set<string>(), needs: 0 };
      p.agents++;
      p.machines.add(a.machine);
      if (a.state === 'needs-you') p.needs++;
      m.set(key, p);
    }
    return [...m.values()].sort((a, b) => a.name.localeCompare(b.name));
  }, [state.fleet]);
}

function HomeSecond({ state, nav, actions }: PlaceProps) {
  // t-5494: a project the person removed from their list is not listed (its agents still are, on Home and in Agents); pinned ones first.
  const list = useProjectList();
  const all = useProjects(state);
  const projects = pinnedFirst(all.filter((p) => !isProjectRemoved(list, p.id)), list, (p) => p.id, (p) => p.name);
  const colourOf = useProjectColourOf(state.fleet);
  const removal = useProjectRemoval(runningIn(state.fleet), 'm-0 mb-1.5');
  // t-5390: a machine's dot follows the link too; while it is down, none is known to be online.
  const live = state.link === 'live';
  const online = live ? state.machines.filter((m) => m.online).length : 0;
  return <>
    <SideTitle labelKey="home-title" />
    <div className="shell-list">
      {/* t-5434: no Projects heading with nothing under it (the first run), as Board's list. */}
      {projects.length > 0 && <Group label={t('shell-projects')} />}
      {removal.line}
      {projects.map((p) => <ProjectRow key={p.id} id={p.id} name={p.name} colourOf={colourOf} onRemove={removal.ask}>
        <ListRow leading={<Icon name="folder" className="size-4 text-muted" />} onClick={() => nav.go('board', p.id)}
          label={<span className="shell-two"><b>{p.name}</b><span>{t('shell-project-line', { count: p.agents, machines: [...p.machines].join(', ') })}</span></span>}
          meta={p.needs > 0 ? <span className="shell-count shell-count--needs">{p.needs}</span> : undefined} />
      </ProjectRow>)}
      <Group label={t('shell-machines')} count={`${online}/${state.machines.length}`} />
      {state.machines.map((m) => <ListRow key={m.id} href={`#/machines/${encodeURIComponent(m.id)}`} menu={machineRowMenu(m, actions.start)} leading={<span aria-hidden className={`shell-dot ${live && m.online ? 'shell-dot--on' : ''}`} />}
        label={<span className="shell-two"><b>{m.name}</b><span>{m.online ? t('ide-status-agents', { count: state.fleet.filter((a) => !a.closed && a.machineId === m.id).length }) : offlineWord(m)}</span></span>} />)}
    </div>
    {removal.dialog}
  </>;
}

// Home: the first request as a card with "N more in Needs you", then the agents (ADR-0024 Amendment A).
const HomeMain = ({ state, actions, nav }: PlaceProps) => (
  <div className="min-h-0 flex-1 overflow-y-auto">
    <FleetConsole fleet={state.fleet} machines={state.machines} approvals={state.approvals} usage={state.usage} link={state.link} now={state.now} onOpen={actions.openFromHome} onStart={actions.start} onResolve={actions.resolve}
      onReview={() => nav.go('needs')} onMore={() => nav.go('needs')} onRetry={actions.retry} pairing={actions.pairing} guest={state.guest} watching={state.watching} framed />
  </div>
);

// The side panel's views as main areas, as their panes draw them.
function DetailsMain(p: PlaceProps & { tab: 'needs' | 'board' | 'messages' | 'changes'; head?: ReactNode }) {
  return <div className="shell-scroll">
    {p.head}
    <DetailsBody {...p} />
  </div>;
}
function DetailsBody({ tab, state, sources, actions }: PlaceProps & { tab: 'needs' | 'board' | 'messages' | 'changes' }) {
  return <Details tab={tab} fleet={state.fleet} machines={state.machines} now={state.now} pairing={actions.pairing} attention={state.attention} approvals={state.approvals} notice={state.notice} changed={state.changed} boards={state.boards} messages={state.messages} usage={state.usage} projects={state.projects} onOpen={actions.openAgent}
      onResolve={actions.resolve} stale={state.link !== 'live'} loadChanges={tab === 'changes' && state.link === 'live' ? sources.loadDiff : undefined} onReview={sources.loadDiff ? actions.review : undefined} onPane={sources.loadDiff ? (id) => actions.openTool('changes', id) : undefined} />;
}

// Needs you: the requests, the one that expires first on top (the second area's order, and the one the main area opens on).
// A request with no deadline (expiresAtMs 0) waits after the ones that expire (agent-191's review of t-4271).
const deadline = (x: { expiresAtMs: number }) => x.expiresAtMs || Infinity;
export const needsOrder = (s: Pick<PanelState, 'approvals'>) => [...s.approvals].sort((a, b) => deadline(a) - deadline(b));
// t-5470: Needs you's second area lists the requests and the agents that wait in their terminals; with neither it is not drawn.
const needsNothing = (state: PanelState) => state.approvals.length === 0 && state.attention.length === 0;

function NeedsSecond({ state, nav, actions }: PlaceProps) {
  const list = needsOrder(state);
  // t-5511: a row's right click is its agent's menu (never Allow or Deny: those stay on the signed request).
  const menuFor = useAgentMenu('row');
  const waiting = state.attention.filter((a) => !state.approvals.some((x) => x.agentId === a.id));
  return <>
    <SideTitle labelKey="attention-title" />
    <div className="shell-list">
      {list.map((x) => {
        // t-4362 (a): the asking agent's avatar (the bell when the window does not know the agent) and the needs dot after how long it waited.
        // The second line names the machine first, so a narrow list cuts the request's words, not where it runs (t-5394).
        const a = state.fleet.find((f) => f.id === x.agentId);
        return <ListRow key={x.id} current={nav.item === x.id} onClick={() => nav.go('needs', x.id)} menu={a ? menuFor(a) : undefined}
          leading={a ? <AgentAvatar accent={a.accent} kind={agentKindOf(a)} size="s" /> : <Icon name="bell" className="size-4 text-needs-you" />}
          label={<span className="shell-two"><b>{x.agentName || x.machineName || x.action}</b><span>{x.machineName ? `${x.machineName} · ` : ''}{t(`office-asks-${askKind(x)}`)}</span></span>}
          meta={<><AskTimes approval={x} className="shell-meta" /><span aria-hidden className="shell-dot shell-dot--needs" /></>} />;
      })}
      {waiting.map((a) => <ListRow key={a.id} onClick={() => actions.openAgent(a.id)} menu={menuFor(a)} leading={<span aria-hidden className="shell-dot shell-dot--needs" />}
        label={<span className="shell-two"><b>{a.name}</b><span>{a.machine}{a.project ? ` · ${a.project}` : ''}</span></span>} />)}
    </div>
  </>;
}

// The chosen request whole (t-4271, NeedsRequest.tsx): the chosen one, else the one that expires first, as Board opens on a project; the
// crumb and the row follow it. With no request, show the agents that wait or the main area's empty state.
function NeedsMain(p: PlaceProps) {
  const { item, go } = p.nav;
  const list = needsOrder(p.state);
  const one = list.find((x) => x.id === item) ?? list[0];
  useEffect(() => { if (one && item !== one.id) go('needs', one.id, true); }, [one, item, go]);
  const gives = useGiveNoticeCount();
  if (!one && (p.state.attention.length || p.actions.pairing?.cards.length || p.state.notice || gives)) return <DetailsMain {...p} tab="needs" />;
  if (!one) return <div className="shell-scroll" data-plugin-notice-needs="">
    <EmptyState icon="check" title={t('attention-empty')} hint={t('shell-calm-needs-hint')} />
  </div>;
  const agent = p.state.fleet.find((a) => a.id === one.agentId);
  const resolve = p.actions.resolve;
  return <div className="shell-scroll">
    {/* Keyed by the request: another one shown is a new card, whose dwell starts again (T44). */}
    <NeedsRequest key={one.id} approval={one} agent={agent} project={agent?.project} stale={p.state.link !== 'live'} onOpen={agent ? () => p.actions.openAgent(agent.id) : undefined}
      onResolve={resolve ? (ok, choice, always) => resolve(one, ok, choice, always) : undefined} />
  </div>;
}

// Agents: one list, four groupings (the same preference Home's tiles follow); its head (filter, project, tabs) is the list's own.
// t-4151 (notes-199.md, Agents offline): while the link is down, one calm card over the list says the agents keep running on their
// machines and how old the view is; the list and the panes are dimmed (shell.css), the top bar keeps the word Offline.
// t-5390: with Home's banner, the one place that offers Retry while the link is down (the top bar only names the state).
function OfflineCard({ since, onRetry }: { since?: number; onRetry?: () => void }) {
  const time = since === undefined ? undefined : new Intl.DateTimeFormat(getLanguage(), { timeStyle: 'short' }).format(since);
  return <div role="status" className="shell-offline" data-offline-card>
    <Icon name="clock" className="size-4 flex-none text-muted" /><span className="min-w-0 flex-1">{t('shell-offline-card', { time: time ?? '—' })}</span>
    {onRetry && <button type="button" className="kit-btn kit-btn--sm flex-none" onClick={onRetry}>{t('link-retry')}</button>}
  </div>;
}

function AgentsSecond({ host, actions, state }: PlaceProps) {
  const by = useGroupBy();
  return <>
    <SideTitle labelKey="shell-place-agents">
      {actions.start && <button type="button" className="kit-btn kit-btn--primary kit-btn--sm" title={t('action-start-agent')} onClick={() => actions.start?.()}><Icon name="plus" className="size-3.5" /><span data-label>{t('action-start-agent')}</span></button>}
    </SideTitle>
    {state.link === 'offline' && <OfflineCard since={host.offlineSince} {...(actions.retry ? { onRetry: actions.retry } : {})} />}
    <div className="shell-fill">{waitingForFleet(state) ? <LoadingList /> : host.agentList(by)}</div>
  </>;
}
// t-4149: while the window waits for the hub and knows nothing yet, the list and the pane show their shape in grey (after 300 ms).
const AgentsMain = ({ state, host }: PlaceProps) => <>{waitingForFleet(state) ? <LoadingPane /> : host.workspace()}</>;

/** Agents' breadcrumb (t-3845): the project, then the agent in the focused pane. The project is the agent's, or the list's filter when no
 *  agent is shown; it narrows the list to its agents. */
export function agentsTrail({ state, nav, host }: PlaceProps): Crumb[] {
  const agent = nav.item !== undefined ? state.fleet.find((a) => a.id === nav.item) : undefined;
  const projectId = agent ? agent.projectId : host.project?.id || undefined;
  const out: Crumb[] = [];
  if (projectId) {
    const name = (agent?.projectId && sameProject(agent.projectId, projectId) && agent.project)
      || state.fleet.find((a) => a.projectId !== undefined && sameProject(a.projectId, projectId) && a.project)?.project
      || projectId;
    const choose = host.project?.choose;
    out.push({ label: visible(name), ...(choose ? { go: () => choose(projectId) } : {}) });
  }
  if (agent) out.push({ label: agent.name });
  return out;
}

/** A Board row's second line (t-4357, the frame's "12 tasks · 4 doing"): its tasks, and how many are being worked on. */
const boardLine = (tasks: readonly { status: string }[]) =>
  t('shell-board-project-line', { count: tasks.length, doing: tasks.filter((x) => x.status === 'claimed').length });

// Board: the projects with a board, how many tasks each has and how many are being done; then All projects, every board at once (t-4270).
// Its head's one primary action is Add task (t-4357).
function BoardSecond({ state, nav }: PlaceProps) {
  const { listed: boards, quiet, removed } = useListedBoards(state);
  const shown = shownBoardOf([...boards, ...quiet], removed, nav.item);
  const colourOf = useProjectColourOf(state.fleet);
  const removal = useProjectRemoval(runningIn(state.fleet), 'm-0 mb-1.5');
  const allBoards = [...boards, ...quiet];
  // The chips (ADR-0024 Amendment C, S4): Mine keeps the projects where one of this person's own agents works, quiet ones too; All has the
  // Quiet projects group at its foot.
  const [chip, setChip] = useState<ProjectChip>('all');
  const mine = (b: { projectId: string }) => agentsOfProject(state.fleet, b.projectId).some((a) => !a.shared);
  const rows = chip === 'mine' ? allBoards.filter(mine) : boards;
  const open = (id: string) => { openBoardPage(id, 'overview'); nav.go('board', id); };
  const row = (b: (typeof boards)[number], strong?: boolean) => {
    const waiting = projectNeeds(state, b.projectId) + reviewOf(b);
    return <ProjectRow key={b.projectId} id={b.projectId} name={b.project} colourOf={colourOf} onRemove={removal.ask}>
      <ListRow current={shown === b.projectId} onClick={() => open(b.projectId)} leading={<Icon name="folder" className="size-4 text-muted" />}
        label={strong ? <b>{b.project}</b> : b.project} sub={boardLine(b.tasks)}
        meta={waiting > 0 ? <span className="kit-count kit-count--needs" title={t('project-row-waiting', { count: waiting })} aria-label={t('project-row-waiting', { count: waiting })}>{waiting}</span> : undefined} />
    </ProjectRow>;
  };
  return <>
    <SideTitle labelKey="shell-place-board" />
    {allBoards.length > 0 && <div className="px-2 pb-1.5"><SegmentedControl variant="chips" label={t('shell-board-show')} value={chip} onChange={setChip}
      items={[{ value: 'all', label: t('projects-chip-all') }, { value: 'mine', label: t('projects-chip-mine') }]} /></div>}
    <div className="shell-list" data-board-projects="">
      {removal.line}
      {allBoards.length > 0 && <ListRow overview current={nav.item === ALL_BOARDS} onClick={() => nav.go('board', ALL_BOARDS)} leading={<Icon name="board" className="size-4 text-muted" />}
        label={t('shell-all-projects')} sub={boardLine(allBoards.flatMap((b) => b.tasks))} />}
      {rows.length > 0 && <ListGroup label={t('shell-group-projects')} count={rows.length} />}
      {rows.map((b) => row(b, true))}
      {allBoards.length === 0 && <SideCalm line={t('board-view-empty-title')} hint={t('board-view-empty-hint')} />}
    </div>
    {chip === 'all' && <BoardQuietRows boards={quiet} shown={shown} colourOf={colourOf} onOpen={open} onRemove={removal.ask} />}
    <BoardRemovedRows boards={removed} />
    {removal.dialog}
  </>;
}
type ProjectChip = 'all' | 'mine';
/** The person's boards (not the ones others write), as Board lists them (t-5494, t-6019): active ones first (pinned first), quiet ones
 *  (no running agent, no open card, no workspace on an online machine) under a collapsed group, and removed ones apart. */
function useListedBoards(state: Pick<PanelState, 'fleet' | 'boards' | 'machines'>) {
  const list = useProjectList();
  return useMemo(() => {
    // t-6238: each project's own board: the hub's copy, or the machine board that stands in for it (`projectBoard`).
    const named = namedBoards(state);
    const own = named.filter((b) => projectBoard(named, b.projectId) === b);
    const onlineNodes = new Set(state.machines.filter((m) => m.online).map((m) => m.id));
    const active = own.filter((b) => !isProjectRemoved(list, b.projectId));
    const listed = pinnedFirst(active.filter((b) => !isQuietProject(b.projectId, state.fleet, state.boards, onlineNodes)), list, (b) => b.projectId, (b) => b.project);
    const quiet = pinnedFirst(active.filter((b) => isQuietProject(b.projectId, state.fleet, state.boards, onlineNodes)), list, (b) => b.projectId, (b) => b.project);
    const removed = own.filter((b) => isProjectRemoved(list, b.projectId));
    return { listed, quiet, removed };
  }, [state, list]);
}
/** The board Board shows: a removed project's board too while it is the one chosen (it was open when the person removed it), else as
 *  shownBoard. */
function shownBoardOf(listed: readonly { projectId: string }[], removed: readonly { projectId: string }[], item: string | undefined) {
  const match = item ? removed.find((b) => sameProject(b.projectId, item)) : undefined;
  return match ? match.projectId : shownBoard(listed, item);
}

/** Board's Quiet projects group (t-6019): projects with no running agent, no open card, and no workspace on a connected machine, folded at first, each with Remove. */
function BoardQuietRows({ boards, shown, colourOf, onOpen, onRemove }: {
  boards: readonly PanelState['boards'][number][];
  shown?: string;
  colourOf: (id: string) => ReturnType<ReturnType<typeof useProjectColourOf>>;
  onOpen: (id: string) => void;
  onRemove: (row: { key: string; name: string }) => void;
}) {
  const [open, setOpen] = useState(false);
  if (boards.length === 0) return null;
  return <>
    <button type="button" className="shell-group w-full cursor-pointer text-start hover:text-ink" aria-expanded={open} data-board-quiet-toggle=""
      onClick={() => setOpen(!open)}>
      <Icon name="chevron" className={`size-3.5 transition-transform duration-150 ${open ? 'rotate-90' : 'rtl:rotate-180'}`} />
      <span>{t('shell-board-quiet')}</span>
      <span className="shell-group__count">{boards.length}</span>
    </button>
    {open && <div className="shell-list" data-board-quiet="">
      {boards.map((b) => (
        <ProjectRow key={b.projectId} id={b.projectId} name={b.project} colourOf={colourOf} onRemove={onRemove}>
          <ListRow current={shown === b.projectId} onClick={() => onOpen(b.projectId)} leading={<Icon name="folder" className="size-4 text-muted" />}
            label={<Two name={b.project} line={boardLine(b.tasks)} />} />
        </ProjectRow>
      ))}
    </div>}
  </>;
}

/** Board's Removed group (t-5494): the projects the person took out of their list that still have a board, folded at first, each with
 *  Put back. Only there while there is one. */
function BoardRemovedRows({ boards }: { boards: readonly { projectId: string; project: string }[] }) {
  const [open, setOpen] = useState(false);
  if (boards.length === 0) return null;
  return <>
    <button type="button" className="shell-group w-full cursor-pointer text-start hover:text-ink" aria-expanded={open} data-board-removed-toggle=""
      onClick={() => setOpen(!open)}>
      <Icon name="chevron" className={`size-3.5 transition-transform duration-150 ${open ? 'rotate-90' : 'rtl:rotate-180'}`} />
      <span>{t('shell-board-removed')}</span>
      <span className="shell-group__count">{boards.length}</span>
    </button>
    {open && <div className="shell-list" data-board-removed="">
      {boards.map((b) => <ListRow key={b.projectId} leading={<Icon name="folder" className="size-4 text-muted" />}
        label={<span className="truncate text-muted">{visible(b.project)}</span>}
        meta={<button type="button" className="ide-chip text-ink" onClick={() => putBackProject(b.projectId, b.project)}
          aria-label={t('project-put-back-named', { name: visible(b.project) })}>{t('project-put-back')}</button>} />)}
    </div>}
  </>;
}

export { ALL_BOARDS };
const BOARD_LAST = 'agora.shell.board.last';
function lastBoard(): string | undefined {
  try { return localStorage.getItem(BOARD_LAST) ?? undefined; } catch { return undefined; }
}
function keepBoard(id: string): void {
  try { localStorage.setItem(BOARD_LAST, id); } catch { /* holds for this visit */ }
}
/** The project whose columns Board shows (t-4270, R3-9): the one chosen, else the one last opened there if it still has a board, else
 *  the first; none for All projects or when no project has a board. */
export function shownBoard(boards: readonly { projectId: string }[], item: string | undefined): string | undefined {
  if (item === ALL_BOARDS) return undefined;
  const ids = boards.map((b) => b.projectId);
  if (item && ids.includes(item)) return item;
  const last = lastBoard();
  return last && ids.includes(last) ? last : ids[0];
}
// Board opens on a project's columns (a card's terminal opens in Agents): the chosen one, else the last opened, else the first (t-4270);
// All projects, or no board at all, shows every project's board as the side panel listed them.
function BoardMain(p: PlaceProps) {
  const boards = namedBoards(p.state);
  // A quiet project (t-6019) opens here as its row in the side list marks it (t-10886): the side and the main area show one board.
  const { listed, quiet, removed } = useListedBoards(p.state);
  const own = [...listed, ...quiet, ...removed];
  const id = shownBoardOf([...listed, ...quiet], removed, p.nav.item);
  const { item, go } = p.nav;
  useEffect(() => {
    if (!id) return;
    keepBoard(id);
    if (item !== id) go('board', id, true);
  }, [id, item, go]);
  // t-10886: a task the palette asked for on a board this place cannot show is let go, so it never opens on a later visit.
  const asked = usePendingOpenTask();
  useEffect(() => { if (asked && !own.some((b) => boardKey(b) === asked.key)) takeOpenTask(); }, [asked, own]);
  const page = useBoardPage(id);
  const board = id ? own.find((b) => sameProject(b.projectId, id)) : undefined;
  // All projects (or no board): every board but the ones the person removed from their list (t-5494).
  if (!board) return <AllProjects {...p} state={{ ...p.state, boards: boards.filter((b) => !removed.some((r) => sameProject(r.projectId, b.projectId))) }} />;
  return <BoardShown {...p} board={board} page={page} removed={removed.some((b) => sameProject(b.projectId, board.projectId))} />;
}
/** All projects in the main area (ADR-0024 Amendment C, S4): every board, and every project's changes under its second tab. With no board
 *  at all it is the board's empty state alone. */
function AllProjects(p: PlaceProps) {
  const { state } = p;
  const page = useBoardPage(ALL_BOARDS);
  if (state.boards.length === 0) return <DetailsMain {...p} tab="board" />;
  const on = page === 'changes' ? 'changes' : 'columns';
  const tasks = state.boards.reduce((n, b) => n + (b.writer ? 0 : b.tasks.length), 0);
  return <div className="shell-scroll">
    <MainHead title={t('shell-all-projects')} facts={t('projects-task-count', { count: tasks })} lead={<Icon name="board" className="size-5 text-muted" />} />
    <DetailTabs tabs={[{ id: 'columns' as const, label: projectTabWord('columns') }, { id: 'changes' as const, label: projectTabWord('changes'), count: state.changed.length }]} current={on}
      label={t('projects-tabs')} onSelect={(id) => openBoardPage(ALL_BOARDS, id)} attrs={(id) => ({ 'data-project-view': id })} />
    <div className="mt-3"><DetailsBody {...p} tab={on === 'changes' ? 'changes' : 'board'} /></div>
  </div>;
}

/** One project in the main area (ADR-0024 Amendment C, S4): its head (name, facts, Add task), its tabs, and the tab chosen; a tab the
 *  project no longer offers (its Flow was turned off, the person lost Board settings) gives way to its Overview. */
function BoardShown(p: PlaceProps & { board: PanelState['boards'][number]; page: BoardPage; removed: boolean }) {
  const { board, state } = p;
  const tabs = useProjectTabs(board);
  const page = tabs.includes(p.page) ? p.page : 'overview';
  // t-10886: a task the palette asked for opens over the columns, so another tab of the project gives way to them.
  const openAsk = useOpenTaskAsk(boardKey(board));
  useEffect(() => { if (openAsk && page !== 'columns') openBoardPage(board.projectId, 'columns'); }, [openAsk, page, board.projectId]);
  const own = agentsOfProject(state.fleet, board.projectId);
  const changed = changesForProject(state.changed, board.projectId);
  const facts = [t('projects-task-count', { count: board.tasks.length }), ...(own.length > 0 ? [t('ide-status-agents', { count: own.length })] : [])].join(' · ');
  return <div className="shell-scroll">
    <MainHead title={board.project} facts={facts} lead={<Icon name="folder" className="size-5 text-muted" />} action={<BoardAddTask board={board} />} />
    {p.removed && <p role="status" data-board-not-listed="" className="m-0 mt-1 flex items-center gap-2 text-sm text-muted">
      <span>{t('shell-board-not-listed')}</span>
      <button type="button" className="ide-chip text-ink" onClick={() => putBackProject(board.projectId, board.project)}>{t('project-put-back')}</button>
    </p>}
    <DetailTabs tabs={tabs.map((id) => ({ id, label: projectTabWord(id), settings: id === 'settings', ...(id === 'changes' ? { count: changed.length } : {}) }))} current={page}
      label={t('projects-tabs')} onSelect={(id) => openBoardPage(board.projectId, id)} attrs={(id) => ({ 'data-project-view': id })} />
    {/* The columns are the scroll area's direct child, as before (shell.css `:has(> [data-board-frame])`), so they fill its height. */}
    {page === 'overview' && <ProjectOverview board={board} state={state} onNeeds={() => p.nav.go('needs')} onOpen={(to) => openBoardPage(board.projectId, to)} />}
    {page === 'columns' && <>
      <BoardRecovery board={board} />
      <BoardFilters board={board} />
      <BoardColumns board={board} queryKey={boardKey(board)} onNavigate={() => p.nav.go('agents')} onOpenFlow={() => openBoardPage(board.projectId, 'flow')} />
    </>}
    {page === 'changes' && <div className="mt-3"><DetailsBody {...p} state={{ ...state, changed }} tab="changes" /></div>}
    {page !== 'overview' && page !== 'columns' && page !== 'changes' && <div className="mt-3"><BoardProjectPage board={board} page={page} machines={state.machines} /></div>}
  </div>;
}

/** The agents with uncommitted changes in a project's folders (`''`: the ones with no project). A project's Changes tab and Overview read it. */
export function changesForProject<T extends { projectId?: string }>(changed: readonly T[], id: string): T[] {
  return changed.filter((a) => (id === '' ? !a.projectId : a.projectId !== undefined && sameProject(a.projectId, id)));
}
// Office: the map's 3D Office in the main area (the map's own switch still offers the flat map).
const MAP_VIEW_KEY = 'agora.map.view';
function OfficeMain({ host }: PlaceProps) {
  useState(() => { try { localStorage.setItem(MAP_VIEW_KEY, 'office'); } catch { /* the map's own default */ } return 0; });
  return <>{host.panel('map')}</>;
}

export const PLACES: readonly Place[] = [
  { id: 'home', icon: 'home', labelKey: 'home-title', Second: HomeSecond, Main: HomeMain },
  { id: 'needs', icon: 'bell', labelKey: 'attention-title', shortKey: 'shell-place-needs-short', count: needsCount, tone: 'needs', itemLabel: (s, id) => { const x = s.approvals.find((y) => y.id === id); return x ? askTitle(x) : undefined; }, Second: NeedsSecond, empty: needsNothing, Main: NeedsMain },
  { id: 'agents', icon: 'agents', labelKey: 'shell-place-agents', count: running, trail: agentsTrail, leave: ({ host }) => host.project?.choose(''), Second: AgentsSecond, Main: AgentsMain },
  { id: 'board', icon: 'board', labelKey: 'shell-place-board', count: doing, itemLabel: (s, id) => id === ALL_BOARDS ? t('shell-all-projects') : namedBoards(s).find((b) => sameProject(b.projectId, id))?.project, Second: BoardSecond, Main: BoardMain },
  chatPlace,
  usagePlace,
  machinesPlace,
  { id: 'office', icon: 'office', labelKey: 'shell-place-office', Main: OfficeMain },
  settingsPlace,
];
