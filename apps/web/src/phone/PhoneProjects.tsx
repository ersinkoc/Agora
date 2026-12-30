import { DemoNavigation } from '../demoNavigation';
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { boardKey, projectBoard, visible, type ApprovalModel, type MachineModel } from '../net/view';
import { sameProject } from '../terminal/typingGrant';
import { Button, DetailTabs, ListGroup, ListRow, Tile } from '../components/kit';
import { phoneBoardKey } from '../components/boardQuery';
import { AgentMenuContext } from '../components/agentMenu';
import { Icon } from '../components/Icon';
import { createPortal } from 'react-dom';
import { ALL_BOARDS } from '../shell/place';
import { BoardAddTask } from '../shell/BoardAddTask';
import { phoneProjectHash } from './nav';
import { Details } from '../components/Inspector';
import { changedFolders } from '../net/paneTools';
import type { BoardModel } from '../net/view';
import { BoardProjectPage, PhoneBoardTasks } from '../shell/DeferredBoard';
import { projectTabWord, useProjectTabs } from '../shell/projectViews';
import { ProjectOverview, agentsOfProject, projectNeeds, reviewOf } from '../shell/projectOverview';
import { changesForProject } from '../shell/BoardPlace';
import type { BoardPage } from '../shell/projectPage';
import { isProjectRemoved, putBackProject, useProjectList } from '../net/projectList';

// t-4361: the phone's Board is a project's tasks as the window's Board draws them (on a phone-narrow screen its columns are tabs with
// their counts, and Add task where the board can be written), on the project chosen last on this device, else the first.
const PHONE_BOARD_KEY = 'agora.shell.board.last';
// The window reads that key as a project's id. Which of a project's boards it was (the shared one or a machine's own) the phone keeps
// beside it, the last chosen first and one a project, so that a reload, a link and Back come to the board they left (t-16326).
const PHONE_BOARDS_KEY = 'agora.phone.boards';
const BOARDS_KEPT = 50;
function chosenBoards(): string[] {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(PHONE_BOARDS_KEY) ?? '[]');
    return Array.isArray(kept) ? kept.filter((id): id is string => typeof id === 'string').slice(0, BOARDS_KEPT) : [];
  } catch { return []; }
}
function phoneBoardId(board: BoardModel) {
  return board.writer ? boardKey(board) : board.projectId;
}
// S7b (t-11055, ADR-0024 Amendment C): a project on the phone has the window's tabs (`useProjectTabs`: Overview, Tasks, Flow, Team,
// Workspaces, Changes, GitHub, Settings last) as the window's row (DetailTabs), which scrolls sideways and folds nothing into a menu. It
// opens on Tasks from the bar (on a phone a project is opened to act; the window opens on Overview); an address names its tab
// (`#/projects/<id>/<tab>`, as the window writes it), and a tab chosen here writes that address, so Back and a link work as in the window.
// F518664: a project the person took off their list (on any device) is not the one the place opens on, and stands last in the choice under
// Removed, as in the window's list; opened, it says so and can be put back.
export function PhoneBoard({ boards: every, machines, agents, approvals, project, asked, onOpen, openFlow, head }: {
  /** The bar's place for the project's head. */ head: HTMLElement | null;
  openFlow: boolean; boards: readonly BoardModel[]; machines: readonly MachineModel[]; agents: readonly AgentTileModel[];
  approvals: readonly ApprovalModel[]; project?: string; asked?: BoardPage; onOpen: (id: string) => void;
}) {
  const go = useContext(DemoNavigation);
  const list = useProjectList();
  const heading = useRef<HTMLHeadingElement>(null);
  const picker = useRef<HTMLSelectElement>(null);
  const restored = useRef<string | undefined>(undefined);
  const kept = useMemo(() => every.filter((b) => !isProjectRemoved(list, b.projectId)), [every, list]);
  const removed = useMemo(() => every.filter((b) => isProjectRemoved(list, b.projectId)), [every, list]);
  const boards = useMemo(() => [...kept, ...removed], [kept, removed]);
  const [chosen, setChosen] = useState<string | undefined>(() => { try { return localStorage.getItem(PHONE_BOARD_KEY) ?? undefined; } catch { return undefined; } });
  const [exact, setExact] = useState(chosenBoards);
  // The board of this project that was chosen last on this phone, if it is still there; else the project's first.
  const boardOf = (id: string) => {
    const own = boards.filter(b => sameProject(b.projectId, id));
    return exact.map(kept => own.find(b => phoneBoardId(b) === kept)).find(Boolean) ?? own.find(b => b.projectId === id) ?? own[0];
  };
  const picked = chosen ? boardOf(chosen) : undefined;
  // The project the address names wins over the last one chosen.
  const named = project === undefined ? undefined : boardOf(project);
  const board = named ?? (picked && !(kept.length > 0 && removed.includes(picked)) ? picked : boards[0]);
  useLayoutEffect(() => {
    const id = restored.current;
    restored.current = undefined;
    if (id && board?.projectId === id && !isProjectRemoved(list, id) && document.activeElement === document.body) {
      (picker.current ?? heading.current)?.focus();
    }
  }, [list, board]);
  const remember = (next: BoardModel) => {
    const others = exact.filter(id => !boards.some(b => phoneBoardId(b) === id && sameProject(b.projectId, next.projectId)));
    const now = [phoneBoardId(next), ...others].slice(0, BOARDS_KEPT);
    setChosen(next.projectId);
    setExact(now);
    try { localStorage.setItem(PHONE_BOARD_KEY, next.projectId); localStorage.setItem(PHONE_BOARDS_KEY, JSON.stringify(now)); } catch { /* holds for this visit */ }
  };
  const [detail, setDetail] = useState<{ project: string; page: BoardPage } | undefined>(() =>
    board && (asked || openFlow) ? { project: phoneBoardId(board), page: asked ?? 'flow' } : undefined);
  // The address moved (Back, a link, the bar's Projects again): show what it names, Tasks for the bare place.
  useEffect(() => {
    if (board) setDetail(asked || openFlow ? { project: phoneBoardId(board), page: asked ?? 'flow' } : undefined);
  }, [project, asked]); // eslint-disable-line react-hooks/exhaustive-deps -- follows the address, not every new board list
  const tabs = useProjectTabs(board ?? PHONE_NO_BOARD);
  const selected = board && phoneBoardId(board);
  // The first role replaces the empty copy with a machine board for this team alone.
  // Follow that transition once, then bind the open page to the actual writer.
  const firstWriter = detail?.page === 'team' && board?.teamOnly && board.writer && sameProject(detail.project, board.projectId)
    && !boards.some(b => b !== board && sameProject(b.projectId, board.projectId));
  const page: BoardPage = detail && (detail.project === selected || firstWriter) && tabs.includes(detail.page) ? detail.page : 'columns';
  useEffect(() => {
    // Only the tab this drawing saw: the address may have moved in the same step and set the new project's tab just above.
    const instead = (next: typeof detail) => setDetail((now) => (now === detail ? next : now));
    if (detail && page === 'columns' && detail.page !== 'columns') instead(undefined);
    else if (detail && selected && detail.project !== selected) instead({ project: selected, page });
  }, [detail, page, selected]);
  const changed = useMemo(() => (board ? changesForProject(changedFolders(agents), board.projectId) : []), [agents, board]);
  // A card opens the agent that holds it, and Review the request it waits on, on the agent's own screen (t-16326), as in the window.
  const cardActions = useMemo(() => ({ open: onOpen }), [onOpen]);
  if (!board) return null;
  const counts: Partial<Record<BoardPage, number>> = { columns: board.tasks.length, changes: changed.length, team: agentsOfProject(agents, board.projectId).length };
  const open = (next: BoardPage) => setDetail(next === 'columns' ? undefined : { project: phoneBoardId(board), page: next });
  const choose = (next: BoardModel | undefined) => {
    if (!next) return;
    remember(next);
    // Another board of the same project moves no address, so the tab goes along here.
    setDetail(page === 'columns' ? undefined : { project: phoneBoardId(next), page });
    go(phoneProjectHash(next.projectId, page));
  };
  const option = (b: BoardModel) => <option key={phoneBoardId(b)} value={phoneBoardId(b)}>
    {visible(b.project)}{b.writer && ` · ${visible(b.writer.name)}`}
  </option>;
  return <div className="phone-board" data-phone-board>
    {head && createPortal(<>
      <button type="button" className="phone-iconbtn" data-phone-projects="" onClick={() => go(phoneProjectHash(ALL_BOARDS, 'overview'))} aria-label={t('phone-back-projects')} title={t('phone-back-projects')}>
        <Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></button>
      <h1 ref={heading} tabIndex={-1} className={boards.length > 1 ? 'sr-only' : 'phone-title'} title={visible(board.project)}>{visible(board.project)}</h1>
      {boards.length > 1 && <label className="phone-project__pick"><span className="sr-only">{t('shell-board-project')}</span>
        <select ref={picker} className="appearance-none" title={visible(board.project)} value={phoneBoardId(board)} onChange={(e) => choose(boards[e.target.selectedIndex])} data-phone-board-project>
          {kept.map(option)}
          {removed.length > 0 && <optgroup label={t('shell-board-removed')}>{removed.map(option)}</optgroup>}
        </select>
        <Icon name="chevron" className="size-4 rotate-90 text-muted" />
      </label>}
      {boards.length === 1 && <span className="flex-1" />}
      <BoardAddTask board={board} askKey={phoneBoardKey(board)} onTasks={() => { open('columns'); go(phoneProjectHash(board.projectId, 'columns')); }} />
    </>, head)}
    {removed.includes(board) && <div className="flex flex-wrap items-center gap-2 pb-2" data-phone-board-removed>
      <span className="min-w-0 flex-1 text-body text-muted">{t('phone-board-removed')}</span>
      <Button onClick={event => {
        restored.current = event.detail === 0 ? board.projectId : undefined;
        putBackProject(board.projectId, board.project);
      }} aria-label={t('project-put-back-named', { name: visible(board.project) })}>{t('project-put-back')}</Button>
    </div>}
    <DetailTabs tabs={tabs.map((id) => ({ id, label: projectTabWord(id), settings: id === 'settings', href: phoneProjectHash(board.projectId, id), count: counts[id] }))}
      current={page} label={t('projects-tabs')} onSelect={open} attrs={(id) => ({ 'data-project-view': id })} />
    {page === 'columns' ? <AgentMenuContext.Provider value={cardActions}><PhoneBoardTasks key={board.projectId} board={board} onOpenFlow={() => open('flow')} /></AgentMenuContext.Provider>
      : <div className="phone-board__page" data-phone-flow={page === 'flow' ? '' : undefined} data-phone-team={page === 'team' ? '' : undefined}
        data-phone-page={page}>
        {page === 'overview' ? <ProjectOverview board={board} state={{ fleet: agents, approvals, changed: changedFolders(agents), now: Date.now() }}
          onNeeds={() => { go('#/'); }} onOpen={(next) => { go(phoneProjectHash(board.projectId, next)); }} />
          : page === 'changes' ? <Details tab="changes" fleet={agents} machines={machines} attention={[]} approvals={[]} changed={changed} boards={[board]} messages={[]} onOpen={onOpen} />
          : <BoardProjectPage board={board} page={page} machines={machines} phone onTasks={() => open('columns')} />}
      </div>}
  </div>;
}
/** The phone's list of projects (t-16326), a step back from a project's page: each with its tasks and how many wait for the person; the ones
 *  taken off the list last, with Put back. */
export function PhoneProjectList({ boards, agents, approvals }: { boards: readonly BoardModel[]; agents: readonly AgentTileModel[]; approvals: readonly ApprovalModel[] }) {
  const go = useContext(DemoNavigation);
  const list = useProjectList();
  // The restored row moves out of Removed. Match the project, even when two have the same name.
  const restored = useRef<string | undefined>(undefined);
  const own = boards.filter((b) => projectBoard(boards, b.projectId) === b);
  const removed = own.filter((b) => isProjectRemoved(list, b.projectId));
  return <div className="phone-details" data-phone-project-list="">
    <div className="shell-list">
      {own.filter((b) => !removed.includes(b)).map((b) => {
        const waiting = projectNeeds({ fleet: agents, approvals }, b.projectId) + reviewOf(b);
        return <ListRow key={b.projectId} onClick={() => go(phoneProjectHash(b.projectId, 'columns'))} leading={<Tile icon="folder" colour="violet" />} label={<b ref={label => {
            if (label && restored.current === b.projectId) {
              restored.current = undefined;
              if (document.activeElement === document.body) label.closest('button')?.focus();
            }
          }}>{visible(b.project)}</b>}
          sub={t('shell-board-project-line', { count: b.tasks.length, doing: b.tasks.filter((x) => x.status === 'claimed').length })}
          meta={waiting > 0 ? <span className="kit-count kit-count--needs" title={t('project-row-waiting', { count: waiting })} aria-label={t('project-row-waiting', { count: waiting })}>{waiting}</span> : undefined} />;
      })}
      {removed.length > 0 && <ListGroup label={t('shell-board-removed')} count={removed.length} />}
      {removed.map((b) => <ListRow key={b.projectId} leading={<Icon name="folder" className="size-4 text-muted" />} label={<span className="truncate text-muted">{visible(b.project)}</span>}
        meta={<Button className="min-h-11" onClick={event => {
          restored.current = event.detail === 0 ? b.projectId : undefined;
          putBackProject(b.projectId, b.project);
        }} aria-label={t('project-put-back-named', { name: visible(b.project) })}>{t('project-put-back')}</Button>} />)}
    </div>
  </div>;
}
const PHONE_NO_BOARD: BoardModel = { projectId: '', project: '', folders: [], tasks: [], leases: [] };
