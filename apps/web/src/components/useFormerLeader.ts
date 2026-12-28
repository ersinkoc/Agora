import { useContext } from 'react';
import { isFormerLeader, teamBoard, teamKey } from '../net/team';
import type { BoardModel } from '../net/view';
import { TeamContext } from './teamSource';

/** t-6710: whether a leader a card's history names (`machine/agent`) is a former one, by the team this window holds for the board (the
 *  one `useBoardCards` shows); false when it holds none. */
export function useFormerLeader(board: BoardModel): (leader: string) => boolean {
  const source = useContext(TeamContext);
  const shown = teamBoard(board);
  const team = shown && source?.teams?.get(teamKey(board.projectId, shown.writer?.id));
  return (leader) => isFormerLeader(team || undefined, leader);
}
