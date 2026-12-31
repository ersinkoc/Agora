import { useLayoutEffect, useMemo, useState, type ComponentPropsWithoutRef, type ReactElement } from 'react';
import type { AgentTileModel } from '../model';
import type { GroupBy } from '../net/fleet';
import { familyAttentionOrder, familyRows, type HelperRow } from '../net/helperFamilies';
import { leaderFirst, type AgentRoleV } from '../net/team';
import { ExplorerRows, ROWS_PER_CHUNK, type MeasuredLists } from './ExplorerRows';

type FamilyWindow = { viewport: HTMLElement | null; current?: string; retained: () => string | undefined; kept: readonly string[]; windowed: boolean; look: string; columns: number };
type Props = {
  agents: readonly AgentTileModel[];
  roles: ReadonlyMap<string, AgentRoleV>;
  folded: ReadonlySet<string>;
  by?: GroupBy;
  urgency: boolean;
  ordered: boolean;
  preserveOrder: boolean;
  tiles: boolean;
  window: FamilyWindow;
  wide: (id: string) => boolean;
  renderRow: (row: HelperRow, helpers: number) => ReactElement<ComponentPropsWithoutRef<'li'>>;
};

/** Local row focus does not rebuild every group's families; factual changes still reach the row renderer. */
export function AgentFamilies({ agents, roles, folded, by, urgency, ordered, preserveOrder, tiles, window, wide, renderRow }: Props) {
  const family = useMemo(() => {
    const live = agents.filter(a => !a.closed);
    const isFolded = (id: string) => folded.has(`~helper:${id}`);
    const sorted = ordered || !urgency ? live : familyAttentionOrder(live, by, isFolded);
    return familyRows(ordered ? sorted : leaderFirst(sorted, roles), by, isFolded, preserveOrder);
  }, [agents, roles, folded, by, urgency, ordered, preserveOrder]);
  const units = useMemo(() => {
    const groups: { id: string; rows: HelperRow[] }[] = [];
    if (tiles) for (const row of family.items) {
      if (row.depth === 0) groups.push({ id: row.agent.id, rows: [] });
      groups[groups.length - 1]!.rows.push(row);
    }
    return groups;
  }, [tiles, family.items]);
  // A long family's own list is windowed too. Its heights stay here while its chunk is away, only for the long families of now.
  const [measured] = useState<MeasuredLists>(() => new Map());
  const long = (unit: { rows: HelperRow[] }) => unit.rows.length > ROWS_PER_CHUNK;
  useLayoutEffect(() => {
    if (!measured.size) return;
    const now = new Set(units.filter(long).map(unit => unit.id));
    for (const id of measured.keys()) if (!now.has(id)) measured.delete(id);
  }, [units, measured]);
  const draw = (row: HelperRow) => renderRow(row, family.counts.get(row.agent.id) ?? 0);
  if (!tiles) return <ExplorerRows {...window} columns={1} items={family.items} idOf={row => row.agent.id} keepWith={family.keepWith} renderRow={draw} />;
  return <ExplorerRows {...window} items={units} idOf={unit => unit.id} sizeOf={unit => unit.rows.length}
    fullRow={unit => (unit.rows[0]?.total ?? 0) > 0 || unit.rows.length > 1 || unit.rows.some(row => wide(row.agent.id))}
    current={family.roots.get(window.current ?? '')} retained={() => family.roots.get(window.retained() ?? '')}
    kept={window.kept.map(id => family.roots.get(id)).filter((id): id is string => !!id)}
    renderRow={unit => unit.rows.length === 1 ? draw(unit.rows[0]!)
      : <li className="helper-family min-w-0" data-helper-family={unit.id} data-wide={unit.rows.some(row => wide(row.agent.id)) || undefined}>
        <ExplorerRows {...window} measured={window.windowed && long(unit) ? measured : undefined} measuredAs={unit.id} windowed={window.windowed && long(unit)} columns={1} items={unit.rows} idOf={row => row.agent.id} keepWith={family.keepWith} renderRow={draw} />
      </li>} />;
}
