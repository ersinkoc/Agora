// t-3326 (Office round 4, gap 18): the Team chat messages an agent has not read yet (ADR-0147 Amendment A), as the window's tiles show
// them, also in the Office: on its desk tag, its Places row and its close-up. The count is the machine's own, so an offline machine's
// agents show none (it may have changed since), as a closed agent shows none.
import { showsUnread } from '../components/UnreadChip';
import type { AgentTileModel } from '../model';
import type { OfficeBuilding } from './model';

/** How many messages `tile`'s agent has not read, for the Office to show: 0 when it shows nothing. */
export function officeUnread(tile: Pick<AgentTileModel, 'unreadMessages' | 'closed'> | undefined, online: boolean): number {
  return online && tile && showsUnread(tile) ? tile.unreadMessages ?? 0 : 0;
}

/** How many of `building`'s agents have mail they have not read: the campus tag's count (t-3326 follow-up). Each agent counts once. */
export function buildingUnread(building: Pick<OfficeBuilding, 'online' | 'floors'>,
  tile: (id: string) => Pick<AgentTileModel, 'unreadMessages' | 'closed'> | undefined): number {
  if (!building.online) return 0;
  const ids = new Set(building.floors.flatMap((floor) => floor.agents.map((agent) => agent.id)));
  let count = 0;
  for (const id of ids) if (officeUnread(tile(id), true) > 0) count += 1;
  return count;
}
