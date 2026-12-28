import { describe, expect, it } from 'vitest';
import { STAGE_TODO } from '../components/boardColumns';
import type { AgentTileModel } from '../model';
import type { BoardModel, BoardTaskModel } from './view';
import { START_CARDS, startCards } from './waitingCards';

const agent = { projectId: 'p', machineId: 'desk' } as AgentTileModel;
const task = (n: number, more: Partial<BoardTaskModel> = {}): BoardTaskModel => ({ id: `p/t-${n}`, taskId: `t-${n}`, title: `task ${n}`, status: 'open', owner: '', ...more });
const board = (tasks: BoardTaskModel[], more: Partial<BoardModel> = {}) => ({ projectId: 'p', project: 'shop', folders: [], leases: [], tasks, ...more }) as BoardModel;
const ids = (boards: BoardModel[] | undefined, a: AgentTileModel = agent) => startCards(boards, a).map((x) => x.taskId);
const run = (state: string) => ({ flowRun: { name: 'f', sha: '', stepId: 's', loopCount: 0, state } }) as Partial<BoardTaskModel>;

describe('the cards an empty conversation offers (t-16175)', () => {
  it('puts the ones marked To do first, then by priority, over both boards, and stops at four', () => {
    const shared = board([task(1), task(2, { fields: { priority: 3 } }), task(3, { fields: { priority: 1 } }), task(4)]);
    const own = board([task(5, { fields: { stage: STAGE_TODO } }), task(6, { fields: { stage: STAGE_TODO, priority: 2 } })], { writer: { id: 'desk', name: 'desk' } });
    expect(ids([shared, own])).toEqual(['t-6', 't-5', 't-2', 't-3']);
    expect(START_CARDS).toBe(4);
  });

  it('leaves out what the agent could not take: held, waiting, finished, not recorded yet, in a flow, or on a frozen board', () => {
    expect(ids([board([task(1, { ownerId: 'desk/agent-2' }), task(2, { ownerHidden: true }), task(3, { fields: { waits: true } as never }), task(4, { status: 'done' }),
      task(5, { status: 'claimed' }), task(6, { taskId: 'local:6' }), task(7, run('running')), task(8, run('waiting')), task(9, run('paused')), task(10, run('ended'))])])).toEqual(['t-10']);
    expect(ids([board([task(1)], { frozen: true })])).toEqual([]);
  });

  it('never offers another project\'s or another machine\'s cards, nor any to an agent without the board\'s tools', () => {
    expect(ids([board([task(1)], { projectId: 'q' }), board([task(2)], { writer: { id: 'lap', name: 'lap' } })])).toEqual([]);
    const one = [board([task(1)])];
    expect(ids(one)).toEqual(['t-1']);
    expect(ids(one, { ...agent, meshReach: { reach: 'none', reason: 'no_mesh_tool' } })).toEqual([]);
    expect(ids(one, { ...agent, projectId: undefined } as unknown as AgentTileModel)).toEqual([]);
    expect(ids(undefined)).toEqual([]);
  });
});
