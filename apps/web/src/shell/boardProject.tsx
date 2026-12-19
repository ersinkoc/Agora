// The Board place's project pages (t-4304, t-10507): the shown project's Team, Flow, Workspaces, GitHub and Board settings, which the old
// frame kept as tabs of the project dialog, open in the main area in place of the columns from the views under the project's title
// (projectViews.tsx); a click on the project's own row goes back to the columns. Which page is open is kept for this visit only.
import { useContext, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { FlowPage } from '../flows/FlowPage';
import { ProjectTeam } from '../components/ProjectTeam';
import { ProjectGitHub } from '../components/ProjectGitHub';
import { BoardReviewSwitch } from '../components/BoardReviewSwitch';
import { BoardNotices } from '../components/BoardNotices';
import { BoardPickup } from '../components/BoardPickup';
import { ProjectWorkspaces } from '../components/ProjectBoard';
import { boardKey, type BoardModel } from '../net/view';
import { boardGroups, useBoardCards } from '../components/BoardView';
import { BoardEditContext } from '../components/BoardTaskDetails';
import { AppliesTo, Button } from '../components/kit';
import { BOARD_SORTS, boardLabels, filterChoices, roleChoices, type BoardQuery } from '../components/boardChores';
import { askAddTask, useSharedBoardQuery } from '../components/boardQuery';
import { PRIORITIES, priorityKey } from '../net/boardEdit';
import type { IconName } from '../components/Icon';
import { visible } from '../net/hidden';

/** The sections of a project beyond its Overview, Tasks (`columns`) and Changes: the ones the phone's frame still draws as its views. */
export type ProjectSection = 'team' | 'flow' | 'workspaces' | 'github' | 'settings';
/** A project's tabs in the main area (ADR-0024 Amendment C, S4): Overview first, Settings last. */
export type BoardPage = 'overview' | 'columns' | 'changes' | ProjectSection;

const BOARD_PAGES: readonly BoardPage[] = ['overview', 'columns', 'changes', 'team', 'flow', 'workspaces', 'github', 'settings'];
/** A page named by an address's section, if it is one. */
export const boardPageOf = (section: string | undefined): BoardPage | undefined => BOARD_PAGES.find((p) => p === section);

let open: { project: string; page: BoardPage } | undefined;
const listeners = new Set<() => void>();
const subscribe = (cb: () => void) => { listeners.add(cb); return () => listeners.delete(cb); };

/** Opens a page of the project in the main area. A project opens on its Overview. */
export function openBoardPage(project: string, page: BoardPage): void {
  open = { project, page };
  for (const l of listeners) l();
}
/** The page the main area shows for this project. */
export function useBoardPage(project: string | undefined): BoardPage {
  return useSyncExternalStore(subscribe, () => (project !== undefined && open?.project === project ? open.page : 'overview'), () => 'overview');
}

export function Two({ name, line, strong }: { name: string; line: string; strong?: boolean }) {
  return <span className="grid min-w-0"><span className={`truncate ${strong ? 'font-semibold' : ''}`}>{name}</span><span className="truncate text-caption font-normal text-muted">{line}</span></span>;
}

/** The main area's page for the shown board other than its columns, under its name and views (t-10507: GitHub and Board settings were
 *  the old frame's project dialog's alone). GitHub's Investigate goes back to the columns, where the new task is. */
export function BoardProjectPage({ board, page, machines, phone }: { board: BoardModel; page: ProjectSection; machines: readonly { id: string; name: string }[]; phone?: boolean }) {
  if (page === 'flow') return <FlowPage board={board} phone={phone} />;
  if (page === 'github') return <ProjectGitHub projectId={board.projectId} showDrafts folderNodes={board.folders.map((f) => f.nodeId)} onInvestigated={() => openBoardPage(board.projectId, 'columns')} />;
  if (page === 'settings') return <div className="grid max-w-3xl content-start gap-4">
    <AppliesTo scope={visible(board.project)} />
    <BoardReviewSwitch projectId={board.projectId} enabled={!!board.reviewEnabled} />
    {board.reviewEnabled && <BoardNotices projectId={board.projectId} />}
    {board.reviewEnabled && <BoardPickup projectId={board.projectId} />}
  </div>;
  return page === 'team' ? <ProjectTeam board={board} machines={machines} /> : <ProjectWorkspaces board={board} machines={machines} />;
}

/** One of the filters above the columns, drawn as a chip that is a menu: the choice shows in it, and it is bold while a filter is in force. */
function FilterChip({ icon, label, value, every, items, onChange }: {
  icon: IconName; label: string; value: string; every?: string; items: readonly { id: string; name: string }[]; onChange: (id: string) => void;
}) {
  return <label className={`ide-chip inline-flex cursor-pointer items-center gap-1.5 pointer-coarse:min-h-11${value && every !== undefined ? ' font-semibold text-ink' : ''}`}>
    <Icon name={icon} className="size-3.5 shrink-0 text-muted" />
    <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)}
      className="min-w-0 max-w-40 cursor-pointer appearance-none truncate border-0 bg-transparent p-0 text-start text-inherit outline-offset-2">
      {every !== undefined && <option value="">{every}</option>}
      {items.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
    </select>
    <Icon name="chevronDown" className="pointer-events-none size-3 shrink-0 text-muted" />
  </label>;
}

/** The shown board's filters above its columns (ADR-0024 Amendment C, S4; they were the second area's Show group): the order, the
 *  grouping, and the agent, machine, role, label and priority filters, as chips. The columns read the same query (`boardQuery.ts`). */
export function BoardFilters({ board }: { board: BoardModel }) {
  const shared = useSharedBoardQuery(boardKey(board));
  const tasks = useBoardCards(board);
  if (!shared) return null;
  const q = shared.query;
  const set = (next: Partial<BoardQuery>) => shared.set({ ...q, ...next });
  const agents = filterChoices(tasks, q, 'agent').map((x) => ({ id: x.id, name: visible(x.name) }));
  const machines = filterChoices(tasks, q, 'machine').map((x) => ({ id: x.id, name: visible(x.name) }));
  const roles = roleChoices(tasks, q).map((r) => ({ id: r, name: t(`team-role-${r}`) }));
  const labels = boardLabels(tasks).map((x) => ({ id: x.id, name: visible(x.name) }));
  const hasPriority = tasks.some((x) => x.fields?.priority) || q.priority !== undefined;
  const ranked = hasPriority || tasks.some((x) => x.fields?.rank);
  const groups = boardGroups(board);
  return <div role="group" aria-label={t('shell-board-show')} className="mt-3 mb-2 flex flex-wrap items-center gap-1.5" data-board-show="">
    <FilterChip icon="arrowUp" label={t('board-sort-label')} value={q.sort} items={BOARD_SORTS.map((v) => ({ id: v, name: t(v === 'added' && ranked ? 'board-sort-backlog' : `board-sort-${v}`) }))}
      onChange={(v) => set({ sort: BOARD_SORTS.find((x) => x === v) ?? q.sort })} />
    <FilterChip icon="grid" label={t('board-group-label')} value={groups.includes(q.group) ? q.group : 'column'} items={groups.map((v) => ({ id: v, name: t(`board-group-${v}`) }))}
      onChange={(v) => set({ group: groups.find((x) => x === v) ?? q.group })} />
    {(agents.length > 0 || q.agent) && <FilterChip icon="agents" label={t('board-filter-agent')} value={q.agent ?? ''} every={t('shell-board-every-agent')} items={agents}
      onChange={(v) => set({ agent: v || undefined })} />}
    {(machines.length > 0 || q.machine) && <FilterChip icon="machine" label={t('board-filter-machine')} value={q.machine ?? ''} every={t('shell-board-every-machine')} items={machines}
      onChange={(v) => set({ machine: v || undefined })} />}
    {(roles.length > 0 || q.role) && <FilterChip icon="shared" label={t('board-filter-role')} value={q.role ?? ''} every={t('shell-board-every-role')} items={roles}
      onChange={(v) => set({ role: (roles.find((r) => r.id === v)?.id) })} />}
    {(labels.length > 0 || q.label) && <FilterChip icon="stack" label={t('board-task-filter-label')} value={q.label ?? ''} every={t('board-task-filter-label')} items={labels}
      onChange={(v) => set({ label: v || undefined })} />}
    {hasPriority && <FilterChip icon="bolt" label={t('board-task-filter-priority')} value={q.priority === undefined ? '' : String(q.priority)} every={t('board-task-filter-priority')}
      items={PRIORITIES.map((p) => ({ id: String(p), name: t(priorityKey(p)) }))} onChange={(v) => set({ priority: v === '' ? undefined : Number(v) })} />}
  </div>;
}

/** The second area's head's one primary action (t-4357, the frame's "Add task"): where this window may add to the shown board (a shared
 *  board, a member's or the owner's live window). It opens the board's columns, which open the new task's dialog. */
export function BoardAddTask({ board }: { board: BoardModel }) {
  const editing = useContext(BoardEditContext);
  if (board.writer || !board.shared || !editing?.edit) return null;
  return <Button variant="primary" size="sm" data-board-add-task="" onClick={(e) => { openBoardPage(board.projectId, 'columns'); askAddTask(boardKey(board), e.currentTarget); }}>
    <Icon name="plus" className="size-4" />{t('board-task-add')}
  </Button>;
}
