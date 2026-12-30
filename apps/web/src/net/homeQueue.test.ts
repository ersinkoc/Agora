// t-11053 S5c (ADR-0024 Amendment C): Home's queue. Its items read back whole, the reports in Review are listed once, the unread rooms and
// conversations follow Team chat's count, and the main area opens on what runs out first.
import { describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import { HOME_NEEDS_ALL, HOME_OVERVIEW, UNREAD_SHOWN, homeDefault, homeNeedsItem, homeReviewItem, needsQueue, parseHomeItem, reviewQueue, unreadQueue, workingAgents } from './homeQueue';
import { fleetParts, fleetPart, homeGroups, workingCounts } from './fleet';
import type { PairCard } from './pairing';
import type { ApprovalModel, BoardModel, BoardTaskModel, MessageModel } from './view';

const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name: id, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'shop', projectId: 'shop', state: 'working', preview: '', terminal: true, ...over });
const ask = (id: string, agentId: string, expiresAtMs = 0): ApprovalModel =>
  ({ id, node: 'n1', localId: id, agentId, agentName: '', machineName: 'laptop', action: 'Edit', detail: `${id}.rs`, expiresAtMs }) as ApprovalModel;
const task = (id: string, status: BoardTaskModel['status'], review = status === 'review'): BoardTaskModel =>
  ({ id: `shop:${id}`, taskId: id, title: id, status, owner: '', ...(review ? { review: { revision: 1, state: 'pending' } } : {}) }) as BoardTaskModel;
const board = (tasks: BoardTaskModel[], writer?: string): BoardModel =>
  ({ projectId: 'shop', project: 'shop', folders: [], leases: [], tasks, ...(writer ? { writer: { id: writer, name: writer } } : {}) });

describe("Home's items", () => {
  it('reads back what it writes, parting at the first slash only, and nothing it does not know', () => {
    for (const key of ['r-1', 'pair:abc', 'n1/approval/7', 'a%2Fb:c']) expect(parseHomeItem(homeNeedsItem(key))).toEqual({ kind: 'needs', key });
    for (const id of ['shop:t-1', 'github.com/acme/shop#main:t-9', 'x/y%z']) expect(parseHomeItem(homeReviewItem(id))).toEqual({ kind: 'review', id });
    expect(parseHomeItem(HOME_OVERVIEW)).toEqual({ kind: 'overview' });
    // t-11691 (the maintainer's Q1): Needs you alone is every request as a card.
    expect(parseHomeItem(HOME_NEEDS_ALL)).toEqual({ kind: 'needs-all' });
    for (const bad of [undefined, '', 'needs/', '/x', 'later/x', 'overview/x']) expect(parseHomeItem(bad)).toBeUndefined();
  });
});

describe("Home's queue", () => {
  it('lists what needs you as the attention list does: what runs out first, then the agents that wait without a request', () => {
    const fleet = [agent('n1/a', { state: 'needs-you' }), agent('n1/b', { state: 'needs-you', since: 5 }), agent('n1/c')];
    const q = needsQueue([ask('late', 'n1/a', 9000), ask('soon', 'n1/a', 1000)], fleet);
    expect(q.map((x) => x.key)).toEqual(['soon', 'late', 'n1/b']);
  });

  it('lists each report in Review once, and no task that is not waiting for a decision', () => {
    const shared = task('t-1', 'review');
    const q = reviewQueue([board([task('t-0', 'claimed'), shared, task('t-2', 'review', false)]), board([shared, task('t-3', 'review')], 'n2')]);
    expect(q.map((x) => [x.task.id, x.board.writer?.id])).toEqual([['shop:t-1', undefined], ['shop:t-3', 'n2']]);
  });

  it("lists the rooms and conversations with unread messages, the latest first, by Team chat's count", () => {
    const fleet = [agent('n1/a', { unreadMessages: 9, unreadSinceMs: 0 }), agent('n1/b'), agent('n2/c', { projectId: 'web', project: 'web' })];
    const msg = (over: Partial<MessageModel>): MessageModel => ({ from: 'x', to: 'y', body: 'hi', atMs: 1, crossMachine: false, ...over });
    const talk = msg({ fromId: 'n1/b', toId: 'n1/a', atMs: 20_000 });
    const room = msg({ fromId: 'n2/c', to: '#shop', toIds: ['n1/a'], atMs: 30_000 });
    const q = unreadQueue(fleet, [talk, room]);
    expect(q.map((x) => [x.kind, x.count])).toEqual([['room', 1], ['talk', 1]]);
    expect(unreadQueue(fleet.map((a) => ({ ...a, unreadMessages: 0 })), [talk, room])).toEqual([]);
    const many = Array.from({ length: 8 }, (_, i) => agent(`n${i + 3}/x`, { unreadMessages: 1, unreadSinceMs: 0 }));
    const talks = many.map((a, i) => msg({ fromId: 'n1/b', toId: a.id, atMs: 1000 + i }));
    expect(unreadQueue([...fleet, ...many], talks).map((x) => x.lastMs)).toEqual([1007, 1006, 1005, 1004, 1003, 1002, 1001, 1000]);
    expect(UNREAD_SHOWN).toBe(5);
  });

  it('opens on the request or join that runs out first, else the first report, else the overview; never on an agent that only waits', () => {
    const waits = agent('n1/w', { state: 'needs-you' });
    const pair = { id: 'p1', expiresMs: 500 } as PairCard;
    expect(homeDefault(needsQueue([ask('r1', 'n1/a', 1000)], [waits], [pair]), [])).toBe(homeNeedsItem('pair:p1'));
    expect(homeDefault(needsQueue([ask('r1', 'n1/a', 1000)], [waits]), [])).toBe(homeNeedsItem('r1'));
    const reviews = reviewQueue([board([task('t-1', 'review')])]);
    expect(homeDefault(needsQueue([], [waits]), reviews)).toBe(homeReviewItem('shop:t-1'));
    expect(homeDefault(needsQueue([], [waits]), [])).toBe(HOME_OVERVIEW);
  });

  it('counts as working only the open agents at work, never one that waits for you', () => {
    const fleet = [agent('a'), agent('b', { state: 'needs-you' }), agent('c', { closed: true }), agent('d', { state: 'idle' })];
    expect(workingAgents(fleet).map((a) => a.id)).toEqual(['a']);
  });

  it('tells apart those whose machine is away, and lists them last in the order they had (F518767)', () => {
    const fleet = [agent('x', { away: true }), agent('a'), agent('y', { away: true, state: 'idle' }), agent('z', { away: true, closed: true }), agent('b')];
    expect(workingAgents(fleet).map((a) => a.id)).toEqual(['a', 'b', 'x']);
    expect(workingCounts(fleet)).toEqual({ working: 2, away: 1 });
    expect(homeGroups(fleet).find((g) => g.key === 'working')?.agents.map((a) => a.id)).toEqual(['a', 'b', 'x']);
  });

  it('counts who stands idle, one that finished and was not looked at yet too, and never a shell, an ended or an away one (t-17929)', () => {
    const fleet = [agent('a'), agent('b', { state: 'idle' }), agent('c', { state: 'finished' }), agent('d', { state: 'needs-you' }),
      agent('e', { state: 'finished', closed: true }), agent('f', { state: 'idle', away: true }), agent('g', { away: true }),
      agent('h', { state: 'idle', kind: 'shell' }), agent('i', { state: 'unknown' })];
    expect(fleet.filter((a) => fleetPart(a) === 'idle').map((a) => a.id)).toEqual(['b', 'c']);
    expect(fleetParts(fleet)).toEqual({ working: workingCounts(fleet).working, idle: 2, waiting: 1, away: 2 });
    expect(fleetParts([])).toEqual({ working: 0, idle: 0, waiting: 0, away: 0 });
  });
});
