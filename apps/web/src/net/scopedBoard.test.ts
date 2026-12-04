// ADR-0049 Amendment B addendum (t-945): a member's window sees its projects' shared board. A task held by an agent on a machine where the
// person does not hold the project comes without its owner and with `ownerRedacted`: the card stays held (not open), says so, and drops
// what it knew of an earlier owner's context.
import { describe, expect, it } from 'vitest';
import { applyEvent, boards, fromSnapshot } from './view';

const projectId = 'p';
const anchor = { agentId: 'alpha/a', capturedAtMs: 5, context: { branch: 'topic/visible' } };
const snapshot = () => fromSnapshot({
  pos: 1,
  nodes: [{ nodeId: 'alpha', online: true }],
  agents: [{ agentId: 'alpha/a', nodeId: 'alpha', projectId, running: true }],
  tasks: [
    { taskId: 't-1', projectId, title: 'Visible work', claimedByAgentId: 'alpha/a', anchor },
    { taskId: 't-2', projectId, title: 'Hidden work', ownerRedacted: true },
    { taskId: 't-3', projectId, title: 'Open work' },
  ],
});
const task = (v: ReturnType<typeof snapshot>, id: string) =>
  boards(v).find(board => board.projectId === projectId)?.tasks.find(t => t.taskId === id);

describe('a task held out of sight', () => {
  it('stays held, with no owner, beside an open task', () => {
    const v = snapshot();
    expect(task(v, 't-2')).toMatchObject({ status: 'claimed', owner: '', ownerHidden: true });
    expect(task(v, 't-2')?.ownerId).toBeUndefined();
    expect(task(v, 't-3')).toMatchObject({ status: 'open', owner: '' });
    expect(task(v, 't-3')?.ownerHidden).toBeUndefined();
    expect(task(v, 't-1')).toMatchObject({ status: 'claimed', ownerId: 'alpha/a' });
    expect(task(v, 't-1')?.ownerHidden).toBeUndefined();
  });

  it('becomes held out of sight when its claim moves away, and forgets the earlier context', () => {
    const v = snapshot();
    expect(v.tasks.get('p/t-1')?.anchor).toBeDefined();
    applyEvent(v, 2, { producerId: 'hub', body: 'taskChanged', taskChanged: { projectId, taskId: 't-1', title: 'Visible work' } });
    expect(task(v, 't-1')).toMatchObject({ status: 'open' });
    applyEvent(v, 3, { producerId: 'hub', body: 'taskChanged', taskChanged: { projectId, taskId: 't-1', title: 'Visible work', ownerRedacted: true } });
    expect(task(v, 't-1')).toMatchObject({ status: 'claimed', owner: '', ownerHidden: true });
    expect(v.tasks.get('p/t-1')?.anchor).toBeUndefined();
    expect(task(v, 't-1')?.context?.branch).toBeUndefined();
    // Back to a visible agent: the mark goes.
    applyEvent(v, 4, { producerId: 'hub', body: 'taskChanged', taskChanged: { projectId, taskId: 't-1', title: 'Visible work', claimedByAgentId: 'alpha/a' } });
    expect(task(v, 't-1')).toMatchObject({ status: 'claimed', ownerId: 'alpha/a' });
    expect(task(v, 't-1')?.ownerHidden).toBeUndefined();
  });

  it('never takes a node\'s own row as held out of sight', () => {
    const v = snapshot();
    // A node never sets the flag; a node's own row with it is not taken as hidden.
    applyEvent(v, 2, { producerId: 'alpha', body: 'taskChanged', taskChanged: { projectId, taskId: 't-9', title: 'Node row', ownerRedacted: true } });
    expect(task(v, 't-9')).toMatchObject({ status: 'open' });
    expect(task(v, 't-9')?.ownerHidden).toBeUndefined();
  });
});
