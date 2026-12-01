import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import type { AgentTileModel } from '../model';
import { boards, fromSnapshot } from '../net/view';
import type { ApprovalModel, BoardModel, BoardTaskModel, MachineModel, MessageModel } from '../net/view';
import { officeActivity, officePlan } from './model';

const machine = (id: string, name = id, online = true): MachineModel =>
  ({ id, name, online, os: 'linux', agentsRunning: 0, lastSeenMs: 1 });
const agent = (id: string, overrides: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name: id, machine: 'same-name', machineId: id.split('/')[0], workspace: 'folder', project: 'project', projectId: 'p',
    state: 'working', preview: '', accent: '', ...overrides });
const board = (tasks: BoardTaskModel[] = []): BoardModel =>
  ({ projectId: 'p', project: 'project', folders: [{ nodeId: 'c', machine: 'quiet', path: '/p' }], leases: [], tasks });
const message = (fromId: string, toId: string, overrides: Partial<MessageModel> = {}): MessageModel =>
  ({ from: fromId, to: toId, fromId, toId, atMs: 1, body: 'hello', crossMachine: false, ...overrides });

describe('Office projection', () => {
  it('groups the same project across enrolled machines, without merging duplicate hostnames', () => {
    const machines = [machine('a', 'same-name'), machine('b', 'same-name'), machine('c', 'quiet', false)];
    const approval: ApprovalModel = { id: 'b/ok', node: 'b', agentId: 'b/1', agentName: 'agent', action: 'write_file', localId: 'ok', detail: '', expiresAtMs: 0 };
    const plan = officePlan(machines, [
      agent('a/1', { kind: 'codex', terminal: true }), agent('b/1', { kind: 'wrongstack-acp', terminal: false }), agent('b/old', { closed: true }),
      agent('unqualified', { machineId: undefined }),
    ], [board()], [approval]);

    expect(plan.map((m) => [m.id, m.online, m.floors[0]?.projectId, m.floors[0]?.agents.map((a) => [a.id, a.state, a.kind, a.terminal])])).toEqual([
      ['c', false, 'p', []],
      ['a', true, 'p', [['a/1', 'working', 'codex', true]]],
      ['b', true, 'p', [['b/1', 'needs-you', 'wrongstack-acp', false]]],
    ]);
  });

  it('uses paper inside a building and capsules between buildings, with authenticated endpoints', () => {
    const plan = officePlan([machine('a'), machine('b'), machine('c', 'offline', false)],
      [agent('a/1'), agent('a/2'), agent('b/1'), agent('c/1')], [], []);
    const events = officeActivity(plan, [
      message('a/1', 'a/2'),
      message('a/1', 'b/1'),
      message('a/1', 'b/1', { via: 'b' }),
      message('a/1', '#project'),
      message('a/1', 'c/1'),
    ], []);
    expect(events.map((e) => [e.kind, e.fromMachine, e.toMachine, e.to])).toEqual([
      ['capsule', 'a', 'b', 'b/1'], ['message', 'a', 'a', 'a/2'],
    ]);
  });

  it('keeps the hub-wide recipient of a delivered handoff beside its display name', () => {
    const view = fromSnapshot({
      agents: [{ agentId: 'a/1', nodeId: 'a', running: true, kind: 'codex' }],
      tasks: [{ projectId: 'p', taskId: 't', title: 'Review' }],
      taskHandoffDeliveries: [{ projectId: 'p', taskId: 't', deliveryId: 'h', receiverAgentId: 'a/1', state: agora.v1.TaskHandoffDeliveryState.TASK_HANDOFF_DELIVERY_STATE_DELIVERED }],
    });
    expect(boards(view)[0]?.tasks[0]?.handoffs?.[0]).toMatchObject({ receiverId: 'a/1', receiver: expect.stringMatching(/^codex · /), state: 'delivered' });
  });

  it('resolves an older local task owner only when unique within its project', () => {
    const shared = board([
      { id: 'p/ambiguous', title: 'Ambiguous owner', status: 'claimed', owner: '1', ownerId: '1' },
      { id: 'p/exact', title: 'Explicit owner', status: 'claimed', owner: 'a/1', ownerId: 'a/1',
        handoffs: [{ id: 'h1', receiver: 'Named agent', receiverId: 'a/2', state: 'delivered', acknowledged: false, errorCode: '' }] },
      { id: 'p/local', title: 'Local owner', status: 'claimed', owner: '2', ownerId: '2' },
    ]);
    const plan = officePlan([machine('a'), machine('b')], [agent('a/1'), agent('a/2'), agent('b/1'), agent('b/2', { projectId: 'else' })], [shared], []);
    expect(officeActivity(plan, [], [shared]).map((event) => [event.kind, event.to])).toEqual([['task', 'a/1'], ['task', 'a/2'], ['task', 'a/2']]);
  });
});
