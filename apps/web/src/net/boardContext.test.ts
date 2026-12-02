import { describe, expect, it } from 'vitest';
import { applyEvent, boards, fromSnapshot } from './view';
import { currentTaskTarget } from '../components/boardTaskNavigation';

const projectId = 'project-a';
const snapshot = () => fromSnapshot({
  pos: 1,
  nodes: [{ nodeId: 'n', online: true }, { nodeId: 'peer', online: true }],
  checkouts: [
    { checkoutId: 'n/c', nodeId: 'n', projectId, path: '/repo' },
    { checkoutId: 'peer/c', nodeId: 'peer', projectId: 'another-project', path: '/repo' },
  ],
  workspaces: [
    { workspaceId: 'n/w', nodeId: 'n', projectId, path: '/repo/src', gitRoot: '/repo', branch: 'topic/a' },
    { workspaceId: 'n/notes', nodeId: 'n', projectId, path: '/notes' },
  ],
  worktrees: [{ worktreeId: 'n/wt', checkoutId: 'n/c', path: '/scratch/review', branch: 'agent/review' }],
  agentWorkspaces: [{ agentId: 'n/a', workspaceId: 'n/w' }, { agentId: 'n/notes', workspaceId: 'n/notes' }],
  agents: [
    { agentId: 'n/a', nodeId: 'n', running: true },
    { agentId: 'n/ended', nodeId: 'n', running: false, worktreeId: 'n/wt' },
    { agentId: 'n/notes', nodeId: 'n', running: true },
    { agentId: 'peer/a', nodeId: 'peer', running: true },
  ],
  terminals: [{ agentId: 'peer/a' }],
  tasks: [
    { taskId: 'open', projectId, title: 'Unassigned' },
    { taskId: 'active', projectId, title: 'Active', claimedByAgentId: 'n/a' },
    { taskId: 'ended', projectId, title: 'Ended', claimedByAgentId: 'n/ended', done: true },
    { taskId: 'notes', projectId, title: 'Notes', claimedByAgentId: 'n/notes' },
    { taskId: 'unknown', projectId, title: 'Unknown', claimedByAgentId: 'n/nope' },
  ],
});
const task = (view: ReturnType<typeof snapshot>, id: string) =>
  boards(view).find(board => board.projectId === projectId)?.tasks.find(task => task.taskId === id);

describe('current task owner context', () => {
  it('resolves the workspace by qualified owner and project IDs', () => {
    const v = snapshot();
    expect(task(v, 'active')?.context).toEqual({
      agentId: 'n/a', path: '/repo/src', branch: 'topic/a', online: true, conversation: true,
    });
    v.agentWorkspaces.set('peer/a', 'peer/w');
    v.workspaces.set('peer/w', { nodeId: 'peer', projectId: 'another-project', path: '/repo/src', gitRoot: '/repo', branch: 'topic/b', managed: false, filesChanged: 0 });
    applyEvent(v, 2, { producerId: 'hub', body: 'taskChanged',
      taskChanged: { projectId, taskId: 'active', title: 'Active', claimedByAgentId: 'peer/a' } });
    expect(task(v, 'active')).toMatchObject({ ownerId: 'peer/a' });
    expect(task(v, 'active')?.context).toBeUndefined();
  });

  it('keeps recorded paths for offline or ended owners and handles a branchless folder', () => {
    const v = snapshot();
    const node = v.nodes.get('n')!;
    v.nodes.set('n', { ...node, online: false });
    expect(task(v, 'active')?.context).toMatchObject({ path: '/repo/src', branch: 'topic/a', online: false });
    v.nodes.set('n', node);
    expect(task(v, 'active')?.context?.online).toBe(true);
    expect(task(v, 'ended')?.context).toMatchObject({ path: '/scratch/review', branch: 'agent/review', online: false });
    expect(task(v, 'notes')?.context).toMatchObject({ path: '/notes', branch: '' });
    expect(task(v, 'open')?.context).toBeUndefined();
    expect(task(v, 'unknown')?.context).toBeUndefined();
  });

  it('switches context on reassignment and clears it on release', () => {
    const v = snapshot();
    const target = { projectId, taskId: `${projectId}/active`, agentId: 'n/a' };
    expect(currentTaskTarget(boards(v), target, 'files')).toBe(true);
    applyEvent(v, 2, { producerId: 'hub', body: 'taskChanged',
      taskChanged: { projectId, taskId: 'active', title: 'Active', claimedByAgentId: 'n/notes' } });
    expect(task(v, 'active')?.context).toMatchObject({ agentId: 'n/notes', path: '/notes' });
    expect(currentTaskTarget(boards(v), target, 'files')).toBe(false);
    applyEvent(v, 3, { producerId: 'hub', body: 'taskChanged',
      taskChanged: { projectId, taskId: 'active', title: 'Active' } });
    expect(task(v, 'active')?.context).toBeUndefined();
  });

  it('clears context when the current workspace disappears even with a fallback worktree', () => {
    const v = snapshot();
    const agent = v.agents.get('n/a')!;
    v.agents.set('n/a', { ...agent, worktreeId: 'n/wt' });
    v.workspaces.delete('n/w');
    expect(task(v, 'active')?.context).toBeUndefined();
    v.worktrees.delete('n/wt');
    expect(task(v, 'ended')?.context).toBeUndefined();
  });

  it('derives no context for a forgotten owner or an owner absent from the visible snapshot', () => {
    const v = snapshot();
    v.forgottenAgents = new Set(['n/a']);
    expect(task(v, 'active')?.context).toBeUndefined();
    v.forgottenAgents.clear();
    v.agents.delete('n/a');
    v.agentWorkspaces.delete('n/a');
    expect(task(v, 'active')).toMatchObject({ ownerId: 'n/a' });
    expect(task(v, 'active')?.context).toBeUndefined();
  });
});

it('keeps an assignment anchor after release and only resolves its exact workspace', () => {
  const view = snapshot();
  const taskId = 'active';
  const workspaceId = 'f'.repeat(64);
  const known = new Map([[workspaceId, 'n/w']]);
  const context = () => boards(view, known).find(board => board.projectId === projectId)?.tasks.find(task => task.taskId === taskId)?.context;
  applyEvent(view, 2, { producerId: 'hub', body: 'taskAnchorChanged', taskAnchorChanged: {
    projectId, taskId, anchor: { agentId: 'n/a', context: { workspaceId, branch: 'old-branch', conversationId: new Uint8Array(16) } },
  } });
  applyEvent(view, 3, { producerId: 'hub', body: 'taskChanged', taskChanged: { projectId, taskId, title: 'Active' } });
  view.agentWorkspaces.set('n/a', 'n/notes');
  expect(context()).toMatchObject({ agentId: 'n/a', path: '/repo/src', branch: 'old-branch', conversation: true });
  view.workspaces.delete('n/w');
  expect(context()).toMatchObject({ path: '', branch: 'old-branch' });
  expect(context()?.anchor?.workspaceRef).toBeUndefined();
});
