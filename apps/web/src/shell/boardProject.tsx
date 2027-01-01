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
import { Menu } from '../layout/Menu';
import { BOARD_SORTS, boardLabels, filterChoices, roleChoices, type BoardQuery } from '../components/boardChores';
import { phoneBoardKey, useSharedBoardQuery } from '../components/boardQuery';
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

/** One of the filters above the columns, a chip that is a menu. In force it stands out and has a × that takes only this filter off. */
function FilterChip({ icon, label, lead, value, every, items, onChange, row }: {
  /** A row of the phone's sheet, which says what it is: a finger has no tooltip. */
  row?: boolean; icon?: IconName; label: string; /** Words before the choice, where the choice alone does not say what it is. */ lead?: string;
  value: string; every?: string; items: readonly { id: string; name: string }[]; onChange: (id: string) => void;
}) {
  const on = !!value && every !== undefined;
  // What the choice is of: said before it where there is room, always in the tooltip and to a screen reader ("Columns by: Stage").
  const name = lead ?? label;
  const select = <label title={row ? undefined : t('board-chip-title', { name, choice: items.find((x) => x.id === value)?.name ?? every ?? '' })} className={`${row ? 'flex min-h-11 px-3 text-body @max-[13rem]:flex-wrap @max-[13rem]:py-2' : 'board-chip'} cursor-pointer items-center gap-1.5 ${on ? 'font-semibold text-ink' : ''}`} data-on={on || undefined}>
    {icon && <Icon name={icon} className={`size-3.5 shrink-0 text-muted ${row ? '' : 'board-chip__lead'}`} />}
    {(row || lead) && <span aria-hidden className={row ? 'flex-1 font-normal text-muted @max-[13rem]:basis-[calc(100%-2rem)]' : 'board-chip__lead text-muted'}>{row ? label : t('board-chip-lead', { name })}</span>}
    <select aria-label={name} value={value} onChange={(e) => onChange(e.target.value)}
      className={`min-w-0 cursor-pointer appearance-none truncate border-0 bg-transparent p-0 text-inherit outline-offset-2 ${row ? 'max-w-56 text-end [text-align-last:end] @max-[13rem]:shrink @max-[13rem]:grow @max-[13rem]:basis-[60%] @max-[13rem]:ps-5 @max-[13rem]:text-start @max-[13rem]:[text-align-last:start]' : 'max-w-40 text-start'}`}>
      {every !== undefined && <option value="">{every}</option>}
      {items.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}
    </select>
    <Icon name="chevronDown" className="pointer-events-none size-3 shrink-0 text-muted" />
  </label>;
  if (row || !on) return select;
  return <span className="inline-flex max-w-full items-center" data-board-filter-on="">{select}
    <button type="button" className="board-chip board-chip--off" aria-label={t('board-filter-off', { name: `${label}: ${items.find((x) => x.id === value)?.name ?? value}` })}
      onClick={() => onChange('')}><Icon name="close" className="size-3" /></button>
  </span>;
}

/** The shown board's order, grouping and filters (ADR-0024 Amendment C, S4), as the places that show them read them. The columns read the
 *  same query (`boardQuery.ts`). */
function useBoardShow(board: BoardModel, queryKey: string) {
  const shared = useSharedBoardQuery(queryKey);
  const tasks = useBoardCards(board);
  if (!shared) return undefined;
  const q = shared.query;
  const set = (next: Partial<BoardQuery>) => shared.set({ ...q, ...next });
  const hasPriority = tasks.some((x) => x.fields?.priority) || q.priority !== undefined;
  const ranked = hasPriority || tasks.some((x) => x.fields?.rank);
  const groups = boardGroups(board);
  const roles = roleChoices(tasks, q);
  const filter = (id: 'agent' | 'label' | 'machine' | 'role' | 'priority', icon: IconName, label: string, every: string, items: { id: string; name: string }[], onChange: (v: string) => void) =>
    ({ id, icon, label, every, items, onChange, value: q[id] === undefined ? '' : String(q[id]), there: items.length > 0 || q[id] !== undefined });
  return {
    sort: { label: t('board-sort-label'), value: q.sort, items: BOARD_SORTS.map((v) => ({ id: v, name: t(v === 'added' && ranked ? 'board-sort-backlog' : `board-sort-${v}`) })),
      onChange: (v: string) => set({ sort: BOARD_SORTS.find((x) => x === v) ?? q.sort }) },
    group: { label: t('board-group-label'), value: groups.includes(q.group) ? q.group : 'column', items: groups.map((v) => ({ id: v, name: t(`board-group-${v}`) })),
      onChange: (v: string) => set({ group: groups.find((x) => x === v) ?? q.group }) },
    filters: [
      filter('agent', 'agents', t('board-filter-agent'), t('shell-board-every-agent'), filterChoices(tasks, q, 'agent').map((x) => ({ id: x.id, name: visible(x.name) })), (v) => set({ agent: v || undefined })),
      filter('label', 'stack', t('board-task-filter-label'), t('board-task-filter-label'), boardLabels(tasks).map((x) => ({ id: x.id, name: visible(x.name) })), (v) => set({ label: v || undefined })),
      filter('machine', 'machine', t('board-filter-machine'), t('shell-board-every-machine'), filterChoices(tasks, q, 'machine').map((x) => ({ id: x.id, name: visible(x.name) })), (v) => set({ machine: v || undefined })),
      filter('role', 'shared', t('board-filter-role'), t('shell-board-every-role'), roles.map((r) => ({ id: r, name: t(`team-role-${r}`) })), (v) => set({ role: roles.find((r) => r === v) })),
      filter('priority', 'bolt', t('board-task-filter-priority'), t('board-task-filter-priority'), hasPriority ? PRIORITIES.map((x) => ({ id: String(x), name: t(priorityKey(x)) })) : [], (v) => set({ priority: v === '' ? undefined : Number(v) })),
    ].filter((x) => x.there),
  };
}
/** The filters that wait in ⋯ until they are in force. */
const FOLDED: readonly string[] = ['machine', 'role', 'priority'];

/** All of it as rows: the phone's sheet (`phone/PhoneBoardShow.tsx`). */
export function BoardFilters({ board, queryKey = boardKey(board) }: { board: BoardModel; queryKey?: string }) {
  const show = useBoardShow(board, queryKey);
  if (!show) return null;
  return <div role="group" aria-label={t('shell-board-show')} className="@container grid grid-cols-[minmax(0,1fr)]" data-board-show="">
    <FilterChip row icon="arrowUp" {...show.sort} />
    <FilterChip row icon="grid" {...show.group} />
    {show.filters.map(({ id, there: _, ...x }) => <FilterChip key={id} row {...x} />)}
  </div>;
}

/** The window's filters beside the search: agent and label, and each of the others while it is in force. */
function BoardFilterChips({ board }: { board: BoardModel }) {
  const show = useBoardShow(board, boardKey(board));
  const shown = show?.filters.filter((x) => !FOLDED.includes(x.id) || x.value !== '') ?? [];
  if (shown.length === 0) return null;
  return <div role="group" aria-label={t('shell-board-show')} className="contents" data-board-show="">
    {shown.map(({ id, there: _, ...x }) => <FilterChip key={id} {...x} />)}
  </div>;
}

/** The row's end: what the columns are, their order, and the machine, role and priority filters in ⋯. */
function BoardOrder({ board }: { board: BoardModel }) {
  const show = useBoardShow(board, boardKey(board));
  if (!show) return null;
  const folded = show.filters.filter((x) => FOLDED.includes(x.id));
  return <div className="ms-auto flex min-w-0 items-center gap-2" data-board-show="">
    <FilterChip {...show.group} lead={t('board-group-lead')} />
    <FilterChip {...show.sort} lead={t('board-sort-lead')} />
    {folded.length > 0 && <Menu label={t('board-filter-more')} className="ide-iconbtn" items={folded.map((x) => ({
      label: x.label === x.every ? t(`board-filter-${x.id}`) : x.label, icon: x.icon, hint: x.items.find((i) => i.id === x.value)?.name,
      items: [{ id: '', name: x.every }, ...x.items].map((i) => ({ label: i.name, checked: i.id === x.value, run: () => x.onChange(i.id) })),
    }))}><Icon name="more" /></Menu>}
  </div>;
}

/** A project's Tasks in the window: what the board asks about first, and the columns with one row of tools above them. The columns stay the
 *  scroll area's direct child (shell.css `:has(> [data-board-frame])`), so they fill its height. */
export function BoardTasks({ board, onNavigate, onOpenFlow }: { board: BoardModel; onNavigate?: () => void; onOpenFlow?: () => void }) {
  return <>
    <BoardRecovery board={board} />
    <BoardColumns board={board} queryKey={boardKey(board)} tools={<BoardFilterChips board={board} />} order={<BoardOrder board={board} />} onNavigate={onNavigate} onOpenFlow={onOpenFlow} />
  </>;
}

/** The same on a phone: the filters are in a sheet beside the search. */
export function PhoneBoardTasks({ board, onOpenFlow }: { board: BoardModel; onOpenFlow?: () => void }) {
  const queryKey = phoneBoardKey(board);
  return <BoardColumns board={board} queryKey={queryKey} tools={<PhoneBoardShow board={board} queryKey={queryKey} />} onOpenFlow={onOpenFlow} />;
}
