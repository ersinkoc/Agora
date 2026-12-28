import { DemoNavigation } from '../demoNavigation';
import { useContext, useEffect, useMemo, useState } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { boardKey, visible, type ApprovalModel, type MachineModel } from '../net/view';
import { sameProject } from '../terminal/typingGrant';
import { Button, DetailTabs } from '../components/kit';
import { phoneProjectHash } from './nav';
import { Details } from '../components/Inspector';
import { changedFolders } from '../net/paneTools';
import type { BoardModel } from '../net/view';
import { BoardProjectPage, PhoneBoardTasks } from '../shell/DeferredBoard';
import { projectTabWord, useProjectTabs } from '../shell/projectViews';
import { ProjectOverview } from '../shell/projectOverview';
import { changesForProject } from '../shell/BoardPlace';
import type { BoardPage } from '../shell/projectPage';
import { isProjectRemoved, putBackProject, useProjectList } from '../net/projectList';

// t-4361: the phone's Board is a project's tasks as the window's Board draws them (on a phone-narrow screen its columns are tabs with
// their counts, and Add task where the board can be written), on the project chosen last on this device, else the first.
const PHONE_BOARD_KEY = 'agora.shell.board.last';
// The window remembers the project. During this visit also distinguish its machine boards.
function phoneBoardId(board: BoardModel) {
  return board.writer ? boardKey(board) : board.projectId;
}
// S7b (t-11055, ADR-0024 Amendment C): a project on the phone has the window's tabs (`useProjectTabs`: Overview, Tasks, Flow, Team,
// Workspaces, Changes, GitHub, Settings last) as the window's row (DetailTabs), which scrolls sideways and folds nothing into a menu. It
// opens on Tasks from the bar (on a phone a project is opened to act; the window opens on Overview); an address names its tab
// (`#/projects/<id>/<tab>`, as the window writes it), and a tab chosen here writes that address, so Back and a link work as in the window.
// F518664: a project the person took off their list (on any device) is not the one the place opens on, and stands last in the choice under
// Removed, as in the window's list; opened, it says so and can be put back.
export function PhoneBoard({ boards: every, machines, agents, approvals, project, asked, onOpen, openFlow }: {
  openFlow: boolean; boards: readonly BoardModel[]; machines: readonly MachineModel[]; agents: readonly AgentTileModel[];
  approvals: readonly ApprovalModel[]; project?: string; asked?: BoardPage; onOpen: (id: string) => void;
}) {
  const go = useContext(DemoNavigation);
  const list = useProjectList();
  const kept = useMemo(() => every.filter((b) => !isProjectRemoved(list, b.projectId)), [every, list]);
  const removed = useMemo(() => every.filter((b) => isProjectRemoved(list, b.projectId)), [every, list]);
  const boards = useMemo(() => [...kept, ...removed], [kept, removed]);
  const [chosen, setChosen] = useState<string | undefined>(() => { try { return localStorage.getItem(PHONE_BOARD_KEY) ?? undefined; } catch { return undefined; } });
  const picked = boards.find(b => phoneBoardId(b) === chosen) ?? boards.find(b => b.projectId === chosen) ?? (chosen ? boards.find(b => sameProject(b.projectId, chosen)) : undefined);
  // The project the address names wins over the last one chosen; a board of it that was chosen (one machine's of several) stays chosen.
  const named = project === undefined ? undefined : picked && sameProject(picked.projectId, project) ? picked : boards.find(b => sameProject(b.projectId, project));
  const board = named ?? (picked && !(kept.length > 0 && removed.includes(picked)) ? picked : boards[0]);
  const remember = (next: BoardModel) => {
    setChosen(phoneBoardId(next));
    try { localStorage.setItem(PHONE_BOARD_KEY, next.projectId); } catch { /* holds for this visit */ }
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
    if (detail && page === 'columns' && detail.page !== 'columns') setDetail(undefined);
    else if (detail && selected && detail.project !== selected) setDetail({ project: selected, page });
  }, [detail, page, selected]);
  const changed = useMemo(() => (board ? changesForProject(changedFolders(agents), board.projectId) : []), [agents, board]);
  if (!board) return null;
  const open = (next: BoardPage) => setDetail(next === 'columns' ? undefined : { project: phoneBoardId(board), page: next });
  const choose = (next: BoardModel | undefined) => {
    if (!next) return;
    remember(next);
    go(phoneProjectHash(next.projectId, page));
  };
  const option = (b: BoardModel) => <option key={phoneBoardId(b)} value={phoneBoardId(b)}>
    {visible(b.project)}{b.writer && ` · ${visible(b.writer.name)}`}
  </option>;
  return <div className="phone-board" data-phone-board>
    <div className="phone-board__head">
      {boards.length > 1 && <label className="phone-board__pick"><span className="sr-only">{t('shell-board-project')}</span>
        <select value={phoneBoardId(board)} onChange={(e) => choose(boards[e.target.selectedIndex])} data-phone-board-project>
          {kept.map(option)}
          {removed.length > 0 && <optgroup label={t('shell-board-removed')}>{removed.map(option)}</optgroup>}
        </select>
      </label>}
      {boards.length === 1 && <h2 className="phone-section__title"><span className="truncate">{visible(board.project)}</span></h2>}
    </div>
    {removed.includes(board) && <div className="flex flex-wrap items-center gap-2 pb-2" data-phone-board-removed>
      <span className="min-w-0 flex-1 text-body text-muted">{t('phone-board-removed')}</span>
      <Button onClick={() => putBackProject(board.projectId, board.project)} aria-label={t('project-put-back-named', { name: visible(board.project) })}>{t('project-put-back')}</Button>
    </div>}
    <DetailTabs tabs={tabs.map((id) => ({ id, label: projectTabWord(id), settings: id === 'settings', href: phoneProjectHash(board.projectId, id), ...(id === 'changes' ? { count: changed.length } : {}) }))}
      current={page} label={t('projects-tabs')} onSelect={open} attrs={(id) => ({ 'data-project-view': id })} />
    {page === 'columns' ? <PhoneBoardTasks key={board.projectId} board={board} onOpenFlow={() => open('flow')} />
      : <div className="phone-board__page" data-phone-flow={page === 'flow' ? '' : undefined} data-phone-team={page === 'team' ? '' : undefined}
        data-phone-page={page}>
        {page === 'overview' ? <ProjectOverview board={board} state={{ fleet: agents, approvals, changed: changedFolders(agents), now: Date.now() }}
          onNeeds={() => { go('#/'); }} onOpen={(next) => { go(phoneProjectHash(board.projectId, next)); }} />
          : page === 'changes' ? <Details tab="changes" fleet={agents} machines={machines} attention={[]} approvals={[]} changed={changed} boards={[board]} messages={[]} onOpen={onOpen} />
          : <BoardProjectPage board={board} page={page} machines={machines} phone onTasks={() => open('columns')} />}
      </div>}
  </div>;
}
const PHONE_NO_BOARD: BoardModel = { projectId: '', project: '', folders: [], tasks: [], leases: [] };
