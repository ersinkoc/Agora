// The Board place's project pages (t-4304, t-10507): the shown project's Team, Flow, Workspaces, GitHub and Board settings, which the old
// frame kept as tabs of the project dialog, open in the main area in place of the columns from the views under the project's title
// (projectViews.tsx); a click on the project's own row goes back to the columns. Which page is open is kept for this visit only.
import { useContext, useId, useState, useSyncExternalStore } from 'react';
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
import { Button } from '../components/kit';
import { BOARD_SORTS, boardLabels, filterChoices, roleChoices, type BoardQuery } from '../components/boardChores';
import { askAddTask, useSharedBoardQuery } from '../components/boardQuery';
import { PRIORITIES, priorityKey } from '../net/boardEdit';
import type { IconName } from '../components/Icon';
import { visible } from '../net/hidden';

export type BoardPage = 'columns' | 'team' | 'flow' | 'workspaces' | 'github' | 'settings';

let open: { project: string; page: BoardPage } | undefined;
const listeners = new Set<() => void>();
const subscribe = (cb: () => void) => { listeners.add(cb); return () => listeners.delete(cb); };

/** Opens a page of the project in the main area ('columns' goes back to its columns). */
export function openBoardPage(project: string, page: BoardPage): void {
  open = page === 'columns' ? undefined : { project, page };
  for (const l of listeners) l();
}
/** The page the main area shows for this project. */
export function useBoardPage(project: string | undefined): BoardPage {
  return useSyncExternalStore(subscribe, () => (project !== undefined && open?.project === project ? open.page : 'columns'), () => 'columns');
}

export function Two({ name, line, strong }: { name: string; line: string; strong?: boolean }) {
  return <span className="grid min-w-0"><span className={`truncate ${strong ? 'font-semibold' : ''}`}>{name}</span><span className="truncate text-caption font-normal text-muted">{line}</span></span>;
}

/** The main area's page for the shown board other than its columns, under its name and views (t-10507: GitHub and Board settings were
 *  the old frame's project dialog's alone). GitHub's Investigate goes back to the columns, where the new task is. */
export function BoardProjectPage({ board, page, machines, phone }: { board: BoardModel; page: Exclude<BoardPage, 'columns'>; machines: readonly { id: string; name: string }[]; phone?: boolean }) {
  if (page === 'flow') return <FlowPage board={board} phone={phone} />;
  if (page === 'github') return <ProjectGitHub projectId={board.projectId} showDrafts folderNodes={board.folders.map((f) => f.nodeId)} onInvestigated={() => openBoardPage(board.projectId, 'columns')} />;
  if (page === 'settings') return <div className="grid max-w-3xl content-start gap-4">
    <BoardReviewSwitch projectId={board.projectId} enabled={!!board.reviewEnabled} />
    {board.reviewEnabled && <BoardNotices projectId={board.projectId} />}
    {board.reviewEnabled && <BoardPickup projectId={board.projectId} />}
  </div>;
  return page === 'team' ? <ProjectTeam board={board} machines={machines} /> : <ProjectWorkspaces board={board} machines={machines} />;
}

const SHOW_KEY = 'agora.shell.board.show';
const keptOpen = (): boolean => { try { return localStorage.getItem(SHOW_KEY) === 'open'; } catch { return false; } };
const keepOpen = (open: boolean): void => { try { localStorage.setItem(SHOW_KEY, open ? 'open' : 'folded'); } catch { /* holds for this visit */ } };

function Choice({ icon, label, value, every, items, onChange }: {
  icon: IconName; label: string; value: string; every?: string; items: readonly { id: string; name: string }[]; onChange: (id: string) => void;
}) {
  return <label className="kit-row cursor-pointer pointer-coarse:min-h-11">
    <Icon name={icon} className="size-4 shrink-0 text-muted" />
    <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)}
      className={`min-w-0 flex-1 cursor-pointer appearance-none truncate rounded-xs border-0 bg-transparent p-0 text-start outline-offset-2 pointer-coarse:min-h-11 ${value ? 'font-semibold text-ink' : 'text-ink'}`}>
      {every !== undefined && <option value="">{every}</option>}
      {items.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
    </select>
    <Icon name="chevronDown" className="pointer-events-none size-3.5 shrink-0 text-muted" />
  </label>;
}

/** The second area's Show group (t-4304, the frame's notes-199 "Board"): the shown board's agent, machine, role, label and priority
 *  filters, folded at first (the choice is kept in this browser); folded, its head counts the filters in force. The columns read the
 *  same query (`boardQuery.ts`). */
export function BoardShowRows({ board }: { board: BoardModel }) {
  const shared = useSharedBoardQuery(boardKey(board));
  const tasks = useBoardCards(board);
  const [open, setOpen] = useState(keptOpen);
  const id = useId();
  if (!shared) return null;
  const q = shared.query;
  const set = (next: Partial<BoardQuery>) => shared.set({ ...q, ...next });
  const agents = filterChoices(tasks, q, 'agent').map((x) => ({ id: x.id, name: visible(x.name) }));
  const machines = filterChoices(tasks, q, 'machine').map((x) => ({ id: x.id, name: visible(x.name) }));
  const roles = roleChoices(tasks, q).map((r) => ({ id: r, name: t(`team-role-${r}`) }));
  const labels = boardLabels(tasks).map((x) => ({ id: x.id, name: visible(x.name) }));
  const hasPriority = tasks.some((x) => x.fields?.priority) || q.priority !== undefined;
  const active = [q.agent, q.machine, q.role, q.label, q.priority].filter((v) => v !== undefined).length;
  // t-4357: the order and the grouping are here too (the frame's Show), so the group is always there for a shown board.
  const ranked = hasPriority || tasks.some((x) => x.fields?.rank);
  const groups = boardGroups(board);
  return <>
    <button type="button" className="shell-group w-full cursor-pointer text-start hover:text-ink" aria-expanded={open} aria-controls={id} data-board-show-toggle=""
      onClick={() => { setOpen(!open); keepOpen(!open); }}>
      <Icon name="chevron" className={`size-3.5 transition-transform duration-150 ${open ? 'rotate-90' : 'rtl:rotate-180'}`} />
      <span>{t('shell-board-show')}</span>
      {active > 0 && <span className="shell-group__count" aria-label={t('shell-board-show-active', { count: active })}>{active}</span>}
    </button>
    {open && <div id={id} className="shell-list" data-board-show="">
      <Choice icon="arrowUp" label={t('board-sort-label')} value={q.sort} items={BOARD_SORTS.map((v) => ({ id: v, name: t(v === 'added' && ranked ? 'board-sort-backlog' : `board-sort-${v}`) }))}
        onChange={(v) => set({ sort: BOARD_SORTS.find((x) => x === v) ?? q.sort })} />
      <Choice icon="grid" label={t('board-group-label')} value={groups.includes(q.group) ? q.group : 'column'} items={groups.map((v) => ({ id: v, name: t(`board-group-${v}`) }))}
        onChange={(v) => set({ group: groups.find((x) => x === v) ?? q.group })} />
      {(agents.length > 0 || q.agent) && <Choice icon="agents" label={t('board-filter-agent')} value={q.agent ?? ''} every={t('shell-board-every-agent')} items={agents}
        onChange={(v) => set({ agent: v || undefined })} />}
      {(machines.length > 0 || q.machine) && <Choice icon="machine" label={t('board-filter-machine')} value={q.machine ?? ''} every={t('shell-board-every-machine')} items={machines}
        onChange={(v) => set({ machine: v || undefined })} />}
      {(roles.length > 0 || q.role) && <Choice icon="shared" label={t('board-filter-role')} value={q.role ?? ''} every={t('shell-board-every-role')} items={roles}
        onChange={(v) => set({ role: (roles.find((r) => r.id === v)?.id) })} />}
      {(labels.length > 0 || q.label) && <Choice icon="stack" label={t('board-task-filter-label')} value={q.label ?? ''} every={t('board-task-filter-label')} items={labels}
        onChange={(v) => set({ label: v || undefined })} />}
      {hasPriority && <Choice icon="bolt" label={t('board-task-filter-priority')} value={q.priority === undefined ? '' : String(q.priority)} every={t('board-task-filter-priority')}
        items={PRIORITIES.map((p) => ({ id: String(p), name: t(priorityKey(p)) }))} onChange={(v) => set({ priority: v === '' ? undefined : Number(v) })} />}
    </div>}
  </>;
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
