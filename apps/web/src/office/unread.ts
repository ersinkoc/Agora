// t-3326 (Office round 4, gap 18): the Team chat messages an agent has not read yet (ADR-0147 Amendment A), as the window's tiles show
// them, also in the Office: on its desk tag, its Places row and its close-up. The count is the machine's own, so an offline machine's
// agents show none (it may have changed since), as a closed agent shows none.
import { showsUnread } from '../components/UnreadChip';
import type { AgentTileModel } from '../model';

/** How many messages `tile`'s agent has not read, for the Office to show: 0 when it shows nothing. */
export function officeUnread(tile: Pick<AgentTileModel, 'unreadMessages' | 'closed'> | undefined, online: boolean): number {
  return online && tile && showsUnread(tile) ? tile.unreadMessages ?? 0 : 0;
}
