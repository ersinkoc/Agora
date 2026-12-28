import { describe, expect, it } from 'vitest';
import { agentTasks as read, openTasks, type Decides } from './agentTasks';
import type { BoardModel, BoardTaskModel, HandoffDeliveryModel } from './view';

const task = (n: number, status: BoardTaskModel['status'], more: Partial<BoardTaskModel> = {}): BoardTaskModel =>
  ({ id: `p/t-${n}`, taskId: `t-${n}`, title: `task ${n}`, status, owner: '', ...more });
const board = (tasks: BoardTaskModel[], more: Partial<BoardModel> = {}): BoardModel => ({ projectId: 'p', project: 'p', folders: [], leases: [], tasks, ...more }) as BoardModel;
const always: Decides = () => true;
const agentTasks = (boards: Parameters<typeof read>[0], of: Parameters<typeof read>[1], decides = always) => read(boards, of, decides);
const mine = { ownerId: 'desk/agent-1' };
const agent = { id: 'desk/agent-1', state: 'working' as const, since: 100_000 };
const ids = (list: readonly { task: BoardTaskModel }[]) => list.map((e) => e.task.taskId);
const handoff = (more: Partial<HandoffDeliveryModel> = {}): HandoffDeliveryModel =>
  ({ id: 'h', receiver: 'x', receiverId: agent.id, state: 'pending', errorCode: '', acknowledged: false, ...more });

describe('an agent\'s cards from the board (t-15999)', () => {
  it('sorts them by what they ask for, and counts the open ones', () => {
    const got = agentTasks([board([
      task(1, 'claimed', { ...mine, claimAt: 200 }), task(2, 'claimed', { ...mine, claimAt: 100 }), task(3, 'review', mine), task(4, 'done', mine),
      task(5, 'open'), task(6, 'claimed', { ownerId: 'desk/agent-2' }), task(7, 'done', { ownerId: 'desk/agent-2' }),
    ])], agent);
    expect([ids(got.now), ids(got.review), ids(got.next), ids(got.done), got.open]).toEqual([['t-2', 't-1'], ['t-3'], [], ['t-4'], 3]);
  });

  it('has nothing without boards', () => {
    expect(agentTasks(undefined, agent)).toEqual({ now: [], next: [], review: [], judged: [], done: [], open: 0 });
  });

  it('says a card given while the agent stood idle is not started, and guesses nothing about one given during a turn', () => {
    const given = [board([task(1, 'claimed', { ...mine, claimAt: 200_000 })])];
    expect(agentTasks(given, { ...agent, state: 'idle' }).next.map((e) => e.why)).toEqual(['given']);
    expect(ids(agentTasks(given, agent).now)).toEqual(['t-1']);
    // Taken in its last turn, or so close to its end that two machines' clocks may differ: in hand.
    expect(ids(agentTasks([board([task(1, 'claimed', { ...mine, claimAt: 50_000 }), task(2, 'claimed', { ...mine, claimAt: 103_000 })])], { ...agent, state: 'idle' }).now)).toEqual(['t-1', 't-2']);
  });

  it('shows a card on its way to the agent until the agent takes it or it fails', () => {
    const at = (h: Partial<HandoffDeliveryModel>) => agentTasks([board([task(1, 'claimed', { ownerId: 'desk/agent-2', handoffs: [handoff(h)] })])], agent).next.map((e) => e.why);
    expect([at({}), at({ acknowledged: true }), at({ state: 'failed' }), at({ receiverId: 'desk/agent-3' })]).toEqual([['handed'], [], [], []]);
  });

  it('counts a machine\'s own board, which may name its agent without the machine', () => {
    const own = (ownerId: string, writer: string) => agentTasks([board([task(1, 'claimed', { ownerId })], { writer: { id: writer, name: writer } })], agent).open;
    expect([own('desk/agent-1', 'desk'), own('agent-1', 'desk'), own('agent-1', 'lap')]).toEqual([1, 1, 0]);
  });

  it('lists the finished ones newest first', () => {
    const done = (n: number, decidedAtMs?: number) => task(n, 'done', { ...mine, ...(decidedAtMs ? { review: { revision: 1, state: 'accepted', decidedAtMs } } : {}) });
    expect(ids(agentTasks([board([done(1), done(2, 50), done(10), done(3, 90)])], agent).done)).toEqual(['t-3', 't-2', 't-10', 't-1']);
  });

  it('keeps what others decide apart, and the button counts it without asking for the person', () => {
    const boards = [board([task(1, 'review', mine), task(2, 'review', mine), task(3, 'claimed', mine), task(4, 'claimed', { ownerId: 'desk/agent-2', handoffs: [handoff()] })])];
    const second: Decides = (e) => e.task.taskId === 't-2';
    const got = agentTasks(boards, agent, second);
    expect([ids(got.review), ids(got.judged), got.open]).toEqual([['t-2'], ['t-1'], 4]);
    expect(openTasks(boards, agent.id, second)).toEqual({ count: 4, needs: true });
    expect(openTasks(boards, agent.id, () => false)).toEqual({ count: 4, needs: false });
    expect(openTasks(boards, 'desk/agent-9', always)).toEqual({ count: 0, needs: false });
  });

  it('reads a board once for all its panes and drawings', () => {
    let reads = 0;
    const cards = [task(1, 'claimed', mine)];
    const one = board(cards);
    const boards = [Object.defineProperty({ ...one }, 'tasks', { get: () => { reads += 1; return cards; } })];
    for (const id of [agent.id, 'desk/agent-2', agent.id]) openTasks(boards, id, always);
    expect(reads).toBe(1);
  });
});
