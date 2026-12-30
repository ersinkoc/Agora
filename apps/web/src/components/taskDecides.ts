import { useCallback, useContext } from 'react';
import { flowAwaitsPerson } from '../flows/flowReview';
import { FlowContext, flowKey, flowOfRun } from '../flows/flowSource';
import type { Decides } from '../net/agentTasks';
import { BoardReviewContext, reviewMayDecide } from './BoardReview';

/** Whether a card in Review waits for the person at this window: they may decide it here, and it is not at a step of a flow that judges it
 *  by itself (a check, a reviewer). A flow or step this window does not know is taken to judge it. */
export function useDecides(): Decides {
  const api = useContext(BoardReviewContext);
  const source = useContext(FlowContext);
  return useCallback(({ board, task }) => {
    if (!task.taskId || task.review?.state !== 'pending' || task.review.reviews || !reviewMayDecide(api, board.writer?.id, board.frozen)) return false;
    const run = task.flowRun;
    if (!run || run.state === 'ended') return true;
    const key = flowKey(board);
    if (!source || key === undefined || !source.offered(key)) return false;
    const flow = source.flow(key);
    return flowAwaitsPerson(flowOfRun(source.flows?.(key) ?? [], flow, run), run);
  }, [api, source]);
}
