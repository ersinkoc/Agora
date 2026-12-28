// A project's Team, Flow, Workspaces, GitHub and Settings, shared by the shell and the phone.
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
import { BoardColumns } from '../components/BoardBody';
import { boardGroups, useBoardCards } from '../components/BoardTools';
import { BoardRecovery } from '../components/BoardRecover';
import { PhoneBoardShow } from '../phone/PhoneBoardShow';
import { AppliesTo } from '../components/kit';
import { BOARD_SORTS, boardLabels, filterChoices, roleChoices, type BoardQuery } from '../components/boardChores';
import { useSharedBoardQuery } from '../components/boardQuery';
import { PRIORITIES, priorityKey } from '../net/boardEdit';
import type { IconName } from '../components/Icon';
import { visible } from '../net/hidden';

import type { ProjectSection } from './projectPage';

export { BoardColumns } from '../components/BoardBody';
export { BoardView } from '../components/BoardView';
export { BoardRecoverNotice } from '../components/BoardRecover';
export { ProjectGitHub } from '../components/ProjectGitHub';

/** The main area's page for the shown board other than its columns, under its name and views (t-10507: GitHub and Board settings were
 *  the old frame's project dialog's alone). GitHub's Investigate goes back to the columns, where the new task is. */
export function BoardProjectPage({ board, page, machines, phone, onTasks }: { board: BoardModel; page: ProjectSection; machines: readonly { id: string; name: string }[]; phone?: boolean; onTasks?: () => void }) {
  if (page === 'flow') return <FlowPage board={board} phone={phone} onOpenBoard={onTasks} />;
  if (page === 'github') return <ProjectGitHub projectId={board.projectId} showDrafts folderNodes={board.folders.map((f) => f.nodeId)} onInvestigated={() => onTasks?.()} />;
  if (page === 'settings') return <div className="grid max-w-3xl content-start gap-4">
    <AppliesTo scope={visible(board.project)} />
    <BoardReviewSwitch projectId={board.projectId} enabled={!!board.reviewEnabled} />
    {board.reviewEnabled && <BoardNotices projectId={board.projectId} />}
    {board.reviewEnabled && <BoardPickup projectId={board.projectId} />}
  </div>;
  return page === 'team' ? <ProjectTeam board={board} machines={machines} /> : <ProjectWorkspaces board={board} machines={machines} />;
}

/** One of the filters above the columns, drawn as a chip that is a menu: the choice shows in it, and it is bold while a filter is in force. */
function FilterChip({ icon, label, value, every, items, onChange, row }: {
  /** A row of the phone's sheet, which says what it is: a finger has no tooltip. */
  row?: boolean; icon: IconName; label: string; value: string; every?: string; items: readonly { id: string; name: string }[]; onChange: (id: string) => void;
}) {
  return <label className={`${row ? 'flex min-h-11 px-3 text-body' : 'ide-chip inline-flex pointer-coarse:min-h-11'} cursor-pointer items-center gap-1.5 ${value && every !== undefined ? 'font-semibold text-ink' : ''}`}>
    <Icon name={icon} className="size-3.5 shrink-0 text-muted" />
    {row && <span aria-hidden className="flex-1 font-normal text-muted">{label}</span>}
    <select aria-label={label} value={value} onChange={(e) => onChange(e.target.value)}
      className={`min-w-0 cursor-pointer appearance-none truncate border-0 bg-transparent p-0 text-inherit outline-offset-2 ${row ? 'max-w-56 text-end [text-align-last:end]' : 'max-w-40 text-start'}`}>
      {every !== undefined && <option value="">{every}</option>}
      {items.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
    </select>
    <Icon name="chevronDown" className="pointer-events-none size-3 shrink-0 text-muted" />
  </label>;
}

/** The shown board's filters above its columns (ADR-0024 Amendment C, S4; they were the second area's Show group): the order, the
 *  grouping, and the agent, machine, role, label and priority filters, as chips. The columns read the same query (`boardQuery.ts`). The
 *  phone has them in a sheet (`phone/PhoneBoardShow.tsx`). */
export function BoardFilters({ board, queryKey = boardKey(board), rows }: { board: BoardModel; queryKey?: string; rows?: boolean }) {
  const shared = useSharedBoardQuery(queryKey);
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
  return <div role="group" aria-label={t('shell-board-show')} className={rows ? 'grid' : 'mt-3 mb-2 flex flex-wrap items-center gap-1.5'} data-board-show="">
    <FilterChip row={rows} icon="arrowUp" label={t('board-sort-label')} value={q.sort} items={BOARD_SORTS.map((v) => ({ id: v, name: t(v === 'added' && ranked ? 'board-sort-backlog' : `board-sort-${v}`) }))}
      onChange={(v) => set({ sort: BOARD_SORTS.find((x) => x === v) ?? q.sort })} />
    <FilterChip row={rows} icon="grid" label={t('board-group-label')} value={groups.includes(q.group) ? q.group : 'column'} items={groups.map((v) => ({ id: v, name: t(`board-group-${v}`) }))}
      onChange={(v) => set({ group: groups.find((x) => x === v) ?? q.group })} />
    {(agents.length > 0 || q.agent) && <FilterChip row={rows} icon="agents" label={t('board-filter-agent')} value={q.agent ?? ''} every={t('shell-board-every-agent')} items={agents}
      onChange={(v) => set({ agent: v || undefined })} />}
    {(machines.length > 0 || q.machine) && <FilterChip row={rows} icon="machine" label={t('board-filter-machine')} value={q.machine ?? ''} every={t('shell-board-every-machine')} items={machines}
      onChange={(v) => set({ machine: v || undefined })} />}
    {(roles.length > 0 || q.role) && <FilterChip row={rows} icon="shared" label={t('board-filter-role')} value={q.role ?? ''} every={t('shell-board-every-role')} items={roles}
      onChange={(v) => set({ role: (roles.find((r) => r.id === v)?.id) })} />}
    {(labels.length > 0 || q.label) && <FilterChip row={rows} icon="stack" label={t('board-task-filter-label')} value={q.label ?? ''} every={t('board-task-filter-label')} items={labels}
      onChange={(v) => set({ label: v || undefined })} />}
    {hasPriority && <FilterChip row={rows} icon="bolt" label={t('board-task-filter-priority')} value={q.priority === undefined ? '' : String(q.priority)} every={t('board-task-filter-priority')}
      items={PRIORITIES.map((p) => ({ id: String(p), name: t(priorityKey(p)) }))} onChange={(v) => set({ priority: v === '' ? undefined : Number(v) })} />}
  </div>;
}

/** A project's Tasks in the window: what the board asks about first, the filters, and the columns, which stay the scroll area's direct
 *  child (shell.css `:has(> [data-board-frame])`), so they fill its height. */
export function BoardTasks({ board, onNavigate, onOpenFlow }: { board: BoardModel; onNavigate?: () => void; onOpenFlow?: () => void }) {
  return <>
    <BoardRecovery board={board} />
    <BoardFilters board={board} />
    <BoardColumns board={board} queryKey={boardKey(board)} onNavigate={onNavigate} onOpenFlow={onOpenFlow} />
  </>;
}

/** The same on a phone: the filters are in a sheet beside the search. */
export function PhoneBoardTasks({ board, onOpenFlow }: { board: BoardModel; onOpenFlow?: () => void }) {
  const queryKey = `phone:${board.projectId}`;
  return <BoardColumns board={board} queryKey={queryKey} ownAdd tools={<PhoneBoardShow board={board} queryKey={queryKey} />} onOpenFlow={onOpenFlow} />;
}
