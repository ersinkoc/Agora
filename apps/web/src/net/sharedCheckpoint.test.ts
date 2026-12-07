// ADR-0156 slice 3 (t-3205 S8, S9, t-3704): a shared-board card carries its holder's checkpoint in the window, from the snapshot and from the
// hub's `taskCheckpointChanged`, and loses it when the task is written again (the hub's projection drops it there too).
import { describe, expect, it } from 'vitest';
import { applyEvent, boards, fromSnapshot } from './view';

const projectId = 'id:shared';
const checkpoint = { claimRevision: 8, holderAgentId: 'laptop/agent-1', summary: 'Parser half done', commits: ['a'.repeat(40)], branch: 'main', writtenAtMs: 1 };
const transfer = { fromAgentId: 'laptop/agent-0', toAgentId: 'laptop/agent-1', atMs: 1 };
const view = (tasks: Parameters<typeof fromSnapshot>[0]['tasks']) => fromSnapshot({
  pos: 1,
  nodes: [{ nodeId: 'laptop', online: true }, { nodeId: 'desk', online: true }],
  agents: [{ agentId: 'laptop/agent-1', nodeId: 'laptop', running: true }],
  tasks,
});
const card = (v: ReturnType<typeof view>, taskId = 't-1') =>
  boards(v).find(board => board.projectId === projectId)?.tasks.find(task => task.taskId === taskId);

describe('a shared-board checkpoint in the window', () => {
  it('comes from the snapshot with the last transfer', () => {
    const v = view([{ taskId: 't-1', projectId, title: 'Port', claimedByAgentId: 'laptop/agent-1', checkpoint, lastTransfer: transfer }]);
    expect(card(v)?.checkpoint).toMatchObject({ summary: 'Parser half done', claimRevision: 8 });
    expect(card(v)?.lastTransfer).toMatchObject({ toAgentId: 'laptop/agent-1' });
  });

  it('comes from the hub\'s event, and the next write of the task drops it but keeps the last transfer', () => {
    const v = view([{ taskId: 't-1', projectId, title: 'Port', claimedByAgentId: 'laptop/agent-1', lastTransfer: transfer }]);
    expect(card(v)?.checkpoint).toBeUndefined();
    applyEvent(v, 2, { producerId: 'hub', body: 'taskCheckpointChanged', taskCheckpointChanged: { projectId, taskId: 't-1', checkpoint } });
    expect(card(v)?.checkpoint?.summary).toBe('Parser half done');
    applyEvent(v, 3, { producerId: 'hub', body: 'taskChanged', taskChanged: { projectId, taskId: 't-1', title: 'Port', claimedByAgentId: 'desk/agent-1' } });
    expect(card(v)?.checkpoint).toBeUndefined();
    expect(card(v)?.lastTransfer).toMatchObject({ toAgentId: 'laptop/agent-1' });
  });

  it('is cleared by the hub, and never taken from a node or for an open or finished task', () => {
    const v = view([
      { taskId: 't-1', projectId, title: 'Port', claimedByAgentId: 'laptop/agent-1', checkpoint },
      { taskId: 'open', projectId, title: 'Open' },
      { taskId: 'done', projectId, title: 'Done', claimedByAgentId: 'laptop/agent-1', done: true },
    ]);
    applyEvent(v, 2, { producerId: 'laptop', body: 'taskCheckpointChanged', taskCheckpointChanged: { projectId, taskId: 't-1' } });
    expect(card(v)?.checkpoint).toBeDefined();
    applyEvent(v, 3, { producerId: 'hub', body: 'taskCheckpointChanged', taskCheckpointChanged: { projectId, taskId: 't-1' } });
    expect(card(v)?.checkpoint).toBeUndefined();
    for (const taskId of ['open', 'done']) {
      applyEvent(v, taskId === 'open' ? 4 : 5, { producerId: 'hub', body: 'taskCheckpointChanged', taskCheckpointChanged: { projectId, taskId, checkpoint } });
      expect(card(v, taskId)?.checkpoint).toBeUndefined();
    }
  });

  // t-3704: the hub's TRANSFERRED line is the card's last hand-on, live; a take-back, a node's line or a line onto another agent is not.
  it('takes the last hand-on from the hub\'s TRANSFERRED line onto the agent holding the card', () => {
    const TRANSFERRED = 15;
    const TAKEN_BACK = 12;
    const v = view([{ taskId: 't-1', projectId, title: 'Port', claimedByAgentId: 'laptop/agent-0' }]);
    const line = (pos: number, producerId: string, kind: number, from: string, to: string) => applyEvent(v, pos, { producerId, body: 'taskHistoryRecorded',
      taskHistoryRecorded: { projectId, taskId: 't-1', entry: { kind, atMs: pos, actorUserId: 'owner', actorAgentId: from, assigneeAgentId: to } } });
    line(2, 'hub', TRANSFERRED, 'laptop/agent-0', 'desk/agent-1');
    line(3, 'laptop', TRANSFERRED, 'desk/agent-1', 'laptop/agent-0');
    line(4, 'hub', TAKEN_BACK, '', 'laptop/agent-0');
    expect(card(v)?.lastTransfer).toBeUndefined();
    applyEvent(v, 5, { producerId: 'hub', body: 'taskChanged', taskChanged: { projectId, taskId: 't-1', title: 'Port', claimedByAgentId: 'desk/agent-1' } });
    line(6, 'hub', TRANSFERRED, 'laptop/agent-0', 'desk/agent-1');
    expect(card(v)?.lastTransfer).toMatchObject({ by: 'owner', fromAgentId: 'laptop/agent-0', toAgentId: 'desk/agent-1', atMs: 6 });
  });

  // t-3205 S11b: a leader's line names the leader in its text and the owner it acted for as its person; read strictly, and only with
  // that person, else it is the owner's own.
  it('takes a leader\'s hand-on from the hub\'s line, with the owner it acted for', () => {
    const TRANSFERRED = 15;
    const v = view([{ taskId: 't-1', projectId, title: 'Port', claimedByAgentId: 'desk/agent-1' }]);
    const line = (pos: number, text: string, actorUserId: string) => applyEvent(v, pos, { producerId: 'hub', body: 'taskHistoryRecorded',
      taskHistoryRecorded: { projectId, taskId: 't-1', entry: { kind: TRANSFERRED, atMs: pos, actorUserId, actorAgentId: 'laptop/agent-0',
        assigneeAgentId: 'desk/agent-1', text } } });
    line(2, 'leader:desk/lead', 'owner');
    expect(card(v)?.lastTransfer).toMatchObject({ by: 'leader:desk/lead', forOwner: 'owner', fromAgentId: 'laptop/agent-0' });
    line(3, 'leader:desk/lead', '');
    expect(card(v)?.lastTransfer).toMatchObject({ by: 'owner', atMs: 3 });
    expect(card(v)?.lastTransfer?.forOwner).toBeUndefined();
    line(4, 'leader:desk', 'owner');
    expect(card(v)?.lastTransfer).toMatchObject({ by: 'owner', atMs: 4 });
  });
});
