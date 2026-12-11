import { describe, expect, it } from 'vitest';
import { applyEvent, fromSnapshot, projectChoices, shown } from './view';

// ADR-0157 Amendment B: the owner forgot a known folder of a machine.
const snapshot = () => fromSnapshot({
  nodes: [{ nodeId: 'n1', hostname: 'Laptop', online: true, lastEventMs: 1 }, { nodeId: 'n2', hostname: 'Server', online: true, lastEventMs: 5 }],
  checkouts: [
    { checkoutId: 'n1/old', nodeId: 'n1', projectId: 'p', path: '/code/old' },
    { checkoutId: 'n1/keep', nodeId: 'n1', projectId: 'q', path: '/code/keep' },
    { checkoutId: 'n2/old', nodeId: 'n2', projectId: 'p', path: '/code/old' },
  ],
  worktrees: [{ worktreeId: 'n1/w', checkoutId: 'n1/old', path: '/code/old-wt', branch: 'b' }],
  workspaces: [{ workspaceId: 'n1/ws', nodeId: 'n1', projectId: 'p', path: '/code/old' }],
});
const folders = (v: ReturnType<typeof snapshot>) => projectChoices(shown(v)).map((c) => `${c.node}:${c.path}`).sort();

describe('a forgotten known folder', () => {
  it('leaves that machine at exactly that path, with its worktrees, and comes back when the machine announces it', () => {
    const view = snapshot();
    applyEvent(view, 10, { producerId: 'hub', body: 'knownFolderForgotten', knownFolderForgotten: { nodeId: 'n1', path: '/code/old' } } as never);
    expect([...view.checkouts.keys()].sort()).toEqual(['n1/keep', 'n2/old']);
    expect(view.worktrees.has('n1/w')).toBe(false);
    expect(view.workspaces.has('n1/ws')).toBe(false);
    expect(folders(view)).not.toContain('n1:/code/old');
    expect(folders(view)).toEqual(expect.arrayContaining(['n1:/code/keep', 'n2:/code/old']));
    applyEvent(view, 11, { producerId: 'n1', body: 'checkoutDiscovered', checkoutDiscovered: { checkoutId: 'old', nodeId: 'n1', projectId: 'p', path: '/code/old' } } as never);
    expect(folders(view)).toContain('n1:/code/old');
  });

  it('is only forgotten by the hub, never by a machine saying so', () => {
    const view = snapshot();
    applyEvent(view, 10, { producerId: 'n1', body: 'knownFolderForgotten', knownFolderForgotten: { nodeId: 'n1', path: '/code/old' } } as never);
    expect(view.checkouts.has('n1/old') && view.workspaces.has('n1/ws')).toBe(true);
  });
});
