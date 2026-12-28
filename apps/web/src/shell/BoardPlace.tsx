// The Projects place: the list of projects with a board, its quiet and removed groups, All projects, and one project's page with its tabs.
import { MainHead } from './mainHead';
import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import { Details } from '../components/Inspector';
import { takeOpenTask, useOpenTaskAsk, usePendingOpenTask } from '../components/boardQuery';
import { Icon } from '../components/Icon';
import { DetailTabs, ListGroup, ListRow, SegmentedControl, Tile } from '../components/kit';
import { projectNames } from '../net/projectNames';
import type { PanelState } from '../layout/panels';
import { ALL_BOARDS, type Place, type PlaceProps } from './place';
import { visible } from '../net/hidden';
import { foldProjectId, sameProject } from '../terminal/typingGrant';
import { BoardAddTask } from './BoardAddTask';
import { BoardProjectPage, BoardTasks } from './DeferredBoard';
import { boardPageOf, type BoardPage } from './projectPage';
import { StateAvatar } from '../components/StateAvatar';
import { TAB_ICON, projectTabWord, useProjectTabs } from './projectViews';
import { ProjectOverview, agentsOfProject, projectNeeds, reviewOf } from './projectOverview';
import { boardKey, projectBoard } from '../net/view';
import { isProjectRemoved, isQuietProject, projectListEntry, putBackProject, runningInProject, useProjectList } from '../net/projectList';
import { useProjectColourOf } from '../net/projectColour';
import { pinnedFirst, projectRowActions, useProjectMenu, useProjectRemoval } from '../components/SidebarProjects';
import { Menu } from '../layout/Menu';
import { contextMenu } from '../layout/ContextMenu';
import { SideHead } from './sideHead';

const doing = (s: PanelState) => s.boards.reduce((n, b) => n + (b.writer ? 0 : b.tasks.filter((x) => x.status === 'claimed').length), 0);

function Two({ name, line, strong }: { name: string; line: string; strong?: boolean }) {
  return <span className="grid min-w-0"><span className={`truncate ${strong ? 'font-semibold' : ''}`}>{name}</span><span className="truncate text-caption font-normal text-muted">{line}</span></span>;
}

/** An empty place's second area (docs/ux/shell-chrome.md): its calm line and one hint, muted, at the top; it never collapses, so the main
 *  area does not jump when something arrives. */
function SideCalm({ line, hint }: { line: string; hint: string }) {
  return <div className="shell-calm" role="status"><p>{line}</p><p>{hint}</p></div>;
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
// A board with no known agent keeps its own name.
function namedBoards(s: Pick<PanelState, 'fleet' | 'boards'>): PanelState['boards'] {
  const names = projectNames(s.fleet);
  return s.boards.map((b) => { const name = names.get(foldProjectId(b.projectId)); return name && name !== b.project ? { ...b, project: name } : b; });
}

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
  const open = (id: string) => nav.go('board', id);
  const row = (b: (typeof boards)[number], strong?: boolean) => {
    const waiting = projectNeeds(state, b.projectId) + reviewOf(b);
    return <ProjectRow key={b.projectId} id={b.projectId} name={b.project} colourOf={colourOf} onRemove={removal.ask}>
      <ListRow current={shown === b.projectId} onClick={() => open(b.projectId)} leading={<Icon name="folder" className="size-4 text-muted" />}
        label={strong ? <b>{b.project}</b> : b.project} sub={boardLine(b.tasks)}
        meta={waiting > 0 ? <span className="kit-count kit-count--needs" title={t('project-row-waiting', { count: waiting })} aria-label={t('project-row-waiting', { count: waiting })}>{waiting}</span> : undefined} />
    </ProjectRow>;
  };
  return <>
    <SideHead labelKey="shell-place-board" />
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
// Projects opens on the chosen tab, or Overview for a project with no tab in its address. All projects defaults to Tasks.
function BoardMain(p: PlaceProps) {
  const boards = namedBoards(p.state);
  // A quiet project (t-6019) opens here as its row in the side list marks it (t-10886): the side and the main area show one board.
  const { listed, quiet, removed } = useListedBoards(p.state);
  const own = [...listed, ...quiet, ...removed];
  const id = shownBoardOf([...listed, ...quiet], removed, p.nav.item);
  const { item, section, go } = p.nav;
  const page = item && id && sameProject(item, id) ? boardPageOf(section) : undefined;
  useEffect(() => {
    if (!id) return;
    keepBoard(id);
    if (item !== id) go('board', id, true, page);
  }, [id, item, page, go]);
  // t-10886: a task the palette asked for on a board this place cannot show is let go, so it never opens on a later visit.
  const asked = usePendingOpenTask();
  useEffect(() => { if (asked && !own.some((b) => boardKey(b) === asked.key)) takeOpenTask(); }, [asked, own]);
  const board = id ? own.find((b) => sameProject(b.projectId, id)) : undefined;
  // All projects (or no board): every board but the ones the person removed from their list (t-5494).
  if (!board) return <AllProjects {...p} state={{ ...p.state, boards: boards.filter((b) => !removed.some((r) => sameProject(r.projectId, b.projectId))) }} />;
  return <BoardShown {...p} board={board} page={page} removed={removed.some((b) => sameProject(b.projectId, board.projectId))} />;
}
/** All projects in the main area (ADR-0024 Amendment C, S4): every board, and every project's changes under its second tab. With no board
 *  at all it is the board's empty state alone. */
function AllProjects(p: PlaceProps) {
  const { state, nav: { item, section, go } } = p;
  const page = item === ALL_BOARDS ? boardPageOf(section) : undefined;
  useEffect(() => {
    if (section && item === ALL_BOARDS && page !== 'changes' && page !== 'columns') go('board', ALL_BOARDS, true);
  }, [item, section, page, go]);
  if (state.boards.length === 0) return <DetailsMain {...p} tab="board" />;
  const on = page === 'changes' ? 'changes' : 'columns';
  const tasks = state.boards.reduce((n, b) => n + (b.writer ? 0 : b.tasks.length), 0);
  return <div className="shell-scroll">
    <MainHead title={t('shell-all-projects')} facts={t('projects-task-count', { count: tasks })} lead={<Icon name="board" className="size-5 text-muted" />} />
    <DetailTabs tabs={[{ id: 'columns' as const, label: projectTabWord('columns') }, { id: 'changes' as const, label: projectTabWord('changes'), count: state.changed.length }]} current={on}
      label={t('projects-tabs')} onSelect={(id) => go('board', ALL_BOARDS, false, id)} attrs={(id) => ({ 'data-project-view': id })} />
    <div className="mt-3"><DetailsBody {...p} tab={on === 'changes' ? 'changes' : 'board'} /></div>
  </div>;
}

/** One project in the main area (ADR-0024 Amendment C, S4): its head (name, facts, Add task), its tabs, and the tab chosen; a tab the
 *  project no longer offers (its Flow was turned off, the person lost Board settings) gives way to its Overview. */
function BoardShown(p: PlaceProps & { board: PanelState['boards'][number]; page?: BoardPage; removed: boolean }) {
  const { board, state, nav: { go } } = p;
  const tabs = useProjectTabs(board);
  // A recognized tab may become available when its project data arrives. Keep its address in the meantime.
  const page = p.page && tabs.includes(p.page) ? p.page : 'overview';
  const openTab = (next: BoardPage) => go('board', board.projectId, false, next === 'overview' ? undefined : next);
  // t-10886: a task the palette asked for opens over the columns, so another tab of the project gives way to them.
  const openAsk = useOpenTaskAsk(boardKey(board));
  useEffect(() => {
    if (openAsk && page !== 'columns') go('board', board.projectId, true, 'columns');
  }, [openAsk, page, board.projectId, go]);
  const own = agentsOfProject(state.fleet, board.projectId);
  const changed = changesForProject(state.changed, board.projectId);
  const machines = new Set(own.map((a) => a.machine).filter(Boolean)).size;
  const total = board.tasks.length;
  const done = board.tasks.filter((x) => x.status === 'done').length;
  const facts = [...(own.length > 0 ? [machines > 1 ? t('projects-agents-on', { count: own.length, machines }) : t('ide-status-agents', { count: own.length })] : []),
    done > 0 ? t('projects-tasks-done', { done, count: total }) : t('projects-task-count', { count: total })].join(' · ');
  const counts: Partial<Record<BoardPage, number>> = { columns: total, changes: changed.length, team: own.length };
  return <div className="shell-scroll">
    <MainHead title={board.project} facts={facts} lead={<Tile icon="folder" colour="violet" />} action={<span className="project-head__end">
      {done > 0 && <DoneRing done={done} total={total} />}
      {own.length > 0 && <HeadAgents agents={own} onOpen={tabs.includes('team') ? () => openTab('team') : undefined} />}
      <BoardAddTask board={board} onTasks={() => openTab('columns')} />
    </span>} />
    {p.removed && <p role="status" data-board-not-listed="" className="m-0 mt-1 flex items-center gap-2 text-sm text-muted">
      <span>{t('shell-board-not-listed')}</span>
      <button type="button" className="ide-chip text-ink" onClick={() => putBackProject(board.projectId, board.project)}>{t('project-put-back')}</button>
    </p>}
    <DetailTabs tabs={tabs.map((id) => ({ id, label: <><Icon name={TAB_ICON[id]} className="size-3.5" />{projectTabWord(id)}</>, settings: id === 'settings', count: counts[id] }))} current={page}
      label={t('projects-tabs')} onSelect={openTab} attrs={(id) => ({ 'data-project-view': id })} />
    {page === 'overview' && <ProjectOverview board={board} state={state} onNeeds={() => p.nav.go('home')} onOpen={openTab} />}
    {page === 'columns' && <BoardTasks board={board} onNavigate={() => p.nav.go('agents')} onOpenFlow={() => openTab('flow')} />}
    {page === 'changes' && <div className="mt-3"><DetailsBody {...p} state={{ ...state, changed }} tab="changes" /></div>}
    {page !== 'overview' && page !== 'columns' && page !== 'changes' && <div className="mt-3"><BoardProjectPage board={board} page={page} machines={state.machines} onTasks={() => openTab('columns')} /></div>}
  </div>;
}

/** How much of the project's work is done, as a ring. */
function DoneRing({ done, total }: { done: number; total: number }) {
  return <svg viewBox="0 0 36 36" className="project-ring" role="img" aria-label={t('projects-tasks-done', { done, count: total })}>
    <title>{t('projects-tasks-done', { done, count: total })}</title>
    <circle cx="18" cy="18" r="15" /><circle cx="18" cy="18" r="15" pathLength="100" strokeDasharray={`${Math.round(100 * done / total)} 100`} data-done="" />
  </svg>;
}

/** The project's agents at the head's end, the first four with their state; a press opens its Team. */
const HEAD_AGENTS = 4;
function HeadAgents({ agents, onOpen }: { agents: PanelState['fleet']; onOpen?: () => void }) {
  const faces = <>{agents.slice(0, HEAD_AGENTS).map((a) => <StateAvatar key={a.id} agent={a} />)}{agents.length > HEAD_AGENTS && <span className="kit-tag">+{agents.length - HEAD_AGENTS}</span>}</>;
  return onOpen
    ? <button type="button" className="project-faces" aria-label={t('projects-open-team', { count: agents.length })} title={t('projects-open-team', { count: agents.length })} data-project-faces="" onClick={onOpen}>{faces}</button>
    : <span className="project-faces" aria-hidden="true">{faces}</span>;
}

/** The agents with uncommitted changes in a project's folders (`''`: the ones with no project). A project's Changes tab and Overview read it. */
export function changesForProject<T extends { projectId?: string }>(changed: readonly T[], id: string): T[] {
  return changed.filter((a) => (id === '' ? !a.projectId : a.projectId !== undefined && sameProject(a.projectId, id)));
}

export const boardPlace: Place = { id: 'board', icon: 'board', labelKey: 'shell-place-board', count: doing, itemLabel: (s, id) => id === ALL_BOARDS ? t('shell-all-projects') : namedBoards(s).find((b) => sameProject(b.projectId, id))?.project, Second: BoardSecond, Main: BoardMain };
