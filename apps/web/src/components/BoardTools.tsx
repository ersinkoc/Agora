// The board's search and, where the page does not have them, its order, grouping and filters; and the cards they choose from.
import { TeamContext } from './teamSource';
import { useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { t } from '../i18n';
import type { BoardModel } from '../net/view';
import { OWNER_MAX, plain } from './boardColumns';
import { BOARD_GROUPS, BOARD_SORTS, FILTER_MAX, boardLabels, filterChoices, filtering, roleChoices, unfiltered, withRoles, type BoardCard, type BoardGroup, type BoardIdentity, type BoardQuery } from './boardChores';
import { Button, FilterField, SegmentedControl } from './kit';
import type { MachineColour } from '../net/machineColour';
import { rolesByAgent, teamBoard, teamKey } from '../net/team';
import { visible } from '../net/hidden';
import { PRIORITIES, priorityKey } from '../net/boardEdit';
import { MachineDot } from './BoardCard';

export function BoardTools({ query, onChange, shown, tasks, groups, colours, add, order, side = false }: {
  query: BoardQuery;
  onChange: (q: BoardQuery) => void;
  shown: number;
  tasks: readonly BoardCard[];
  groups: readonly BoardGroup[];
  colours: ReadonlyMap<string, MachineColour>;
  add?: ReactNode;
  /** The row's end, after the count: how the columns are made and ordered. */
  order?: ReactNode;
  /** The window's second area holds the agent, machine, role, label and priority filters, the order and the grouping (t-4304, t-4357). */
  side?: boolean;
}) {
  // The field can be narrow even on a desktop with both sidebars open. Keep the full hint available at every width.
  const input = useRef<HTMLInputElement>(null);
  const [compact, setCompact] = useState(false);
  useEffect(() => {
    const field = input.current;
    if (!field || typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(([entry]) => {
      if (entry) setCompact(entry.contentRect.width < 27 * (parseFloat(getComputedStyle(field).fontSize) || 16));
    });
    watch.observe(field);
    return () => watch.disconnect();
  }, []);
  const hint = t('board-filter-placeholder');
  const withFacets = !side;
  const facets = (by: 'agent' | 'machine', items: BoardIdentity[]) => items.length > 0 &&
    <div role="group" aria-label={t(`board-filter-${by}`)} className="flex min-w-0 flex-wrap items-center gap-1">
      <span className="text-caption text-muted">{t(`board-filter-${by}`)}</span>
      {items.map(({ id, name }) => <button key={id} type="button" aria-pressed={query[by] === id} title={visible(name)}
        className="kit-tag max-w-48 cursor-pointer gap-1 hover:text-ink aria-pressed:bg-surface-raised aria-pressed:text-accent aria-pressed:ring-1 aria-pressed:ring-accent pointer-coarse:min-h-11"
        onClick={() => onChange({ ...query, [by]: query[by] === id ? undefined : id })}>
        {by === 'machine' && <MachineDot id={id} colours={colours} />}
        <span className="min-w-0 truncate" dir="auto">{plain(name, OWNER_MAX)}</span>
      </button>)}
    </div>;
  const agents = filterChoices(tasks, query, 'agent');
  const machines = filterChoices(tasks, query, 'machine');
  const roles = roleChoices(tasks, query);
  const labels = useMemo(() => boardLabels(tasks), [tasks]);
  const hasPriority = tasks.some(task => task.fields?.priority) || query.priority !== undefined;
  const ranked = hasPriority || tasks.some(task => task.fields?.rank);
  return (
    <div data-board-tools="" className="flex max-h-[45%] flex-none flex-wrap items-center gap-2 overflow-auto border-b border-edge bg-surface-0 px-3 py-2">
      <FilterField inputRef={input} value={query.text} maxLength={FILTER_MAX} label={t('board-filter-label')}
        placeholder={order ? t('board-filter-tasks', { count: tasks.length }) : compact ? undefined : hint} aria-description={hint} title={hint}
        className={order ? 'max-w-60 flex-[1_1_8rem]' : compact ? 'flex-[1_1_8rem]' : 'flex-[1_1_14rem]'} onChange={(text) => onChange({ ...query, text })} />
      {add}
      {!side && <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-2">
        <SegmentedControl label={t('board-sort-label')} value={query.sort} onChange={(sort) => onChange({ ...query, sort })}
          items={BOARD_SORTS.map(value => {
            const label = t(value === 'added' && ranked ? 'board-sort-backlog' : `board-sort-${value}`);
            return { value, label, title: label };
          })} />
        <SegmentedControl label={t('board-group-label')} value={query.group} onChange={(group) => onChange({ ...query, group })}
          items={groups.map((v) => ({ value: v, label: t(`board-group-${v}`), title: t(`board-group-${v}`) }))} />
      </div>}
      {withFacets && (hasPriority || labels.length > 0 || query.label) && <div className="flex min-w-0 flex-wrap gap-2">
        {hasPriority && <select aria-label={t('board-task-filter-priority')} value={query.priority ?? ''} className="min-h-11 rounded-s border border-input-line bg-input px-2 text-sm"
          onChange={event => onChange({ ...query, priority: event.target.value === '' ? undefined : Number(event.target.value) })}>
          <option value="">{t('board-task-filter-priority')}</option>
          {PRIORITIES.map(priority => <option key={priority} value={priority}>{t(priorityKey(priority))}</option>)}
        </select>}
        {(labels.length > 0 || query.label) && <select aria-label={t('board-task-filter-label')} value={query.label ?? ''} className="max-w-48 min-h-11 rounded-s border border-input-line bg-input px-2 text-sm"
          onChange={event => onChange({ ...query, label: event.target.value || undefined })}>
          <option value="">{t('board-task-filter-label')}</option>
          {labels.map(label => <option key={label.id} value={label.id}>{visible(label.name)}</option>)}
        </select>}
      </div>}
      {withFacets && (agents.length > 0 || machines.length > 0 || roles.length > 0) && <div className="flex w-full min-w-0 flex-wrap items-center gap-x-4 gap-y-2">
        {facets('agent', agents)}
        {facets('machine', machines)}
        {roles.length > 0 && <div role="group" aria-label={t('board-filter-role')} className="flex min-w-0 flex-wrap items-center gap-1">
          <span className="text-caption text-muted">{t('board-filter-role')}</span>
          {roles.map(role => <button key={role} type="button" aria-pressed={query.role === role} data-board-role={role}
            className="kit-tag cursor-pointer hover:text-ink aria-pressed:bg-surface-raised aria-pressed:text-accent aria-pressed:ring-1 aria-pressed:ring-accent pointer-coarse:min-h-11"
            onClick={() => onChange({ ...query, role: query.role === role ? undefined : role })}>{t(`team-role-${role}`)}</button>)}
        </div>}
      </div>}
      {filtering(query) && <span role="status" className="text-caption text-muted">{t('board-filter-count', { count: shown, total: tasks.length })}</span>}
      {order && filtering(query) && <Button size="sm" variant="ghost" data-board-filter-clear="" aria-label={t('board-filter-clear')} onClick={() => { onChange(unfiltered(query)); input.current?.focus(); }}>{t('board-filter-clear-short')}</Button>}
      {order}
    </div>
  );
}

/** How a board's cards may be grouped: by machine only where the project spans more than one. */
export function boardGroups(board: Pick<BoardModel, 'folders' | 'tasks'>): readonly BoardGroup[] {
  const ids = new Set(board.folders.map(folder => folder.nodeId));
  for (const task of board.tasks) if (task.machine) ids.add(task.machine.id);
  return ids.size > 1 ? BOARD_GROUPS : BOARD_GROUPS.filter(group => group !== 'machine');
}

/** The board's cards with each holder's team role (ADR-0155 point 10), as its columns and the window's Show rows (t-4304) filter them. */
export function useBoardCards(board: BoardModel): readonly BoardCard[] {
  const team = useContext(TeamContext);
  const teamWriter = teamBoard(board)?.writer?.id;
  const shownTeam = teamBoard(board) && team?.teams?.get(teamKey(board.projectId, teamWriter));
  return useMemo(() => withRoles(board.tasks, rolesByAgent(shownTeam, team?.agents ?? [])), [board.tasks, shownTeam, team?.agents]);
}
