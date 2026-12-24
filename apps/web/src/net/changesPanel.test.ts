import { expect, it } from 'vitest';
import { changedFolders } from './paneTools';
import { applyEvent, emptyView, fromSnapshot, tiles } from './view';

// #1017: two agents started one after the other in one folder (no separate workspace). The machine registers the folder again for the
// second agent, with no count (it is counted by its Git watcher, which reported it once already); the right panel's Changes must still
// list the folder with its changed files, as the review of either agent does.
it('lists a shared folder with its changes after a second agent registers it again', () => {
  const v = emptyView();
  let pos = 0;
  const ev = (body: string, value: object) => applyEvent(v, ++pos, { producerId: 'n', body, [body]: value } as Parameters<typeof applyEvent>[2]);
  ev('nodeOnline', { nodeId: 'n', hostname: 'blackview' });
  const folder = { workspaceId: 'directory:/work/proj', nodeId: 'n', projectId: 'id:proj', path: '/work/proj', gitRoot: '/work/proj', branch: 'main', filesChanged: 0 };
  const start = (agentId: string) => {
    ev('workspaceRegistered', folder);
    ev('agentWorkspaceBound', { agentId, workspaceId: folder.workspaceId });
    ev('agentStarted', { agentId, nodeId: 'n', projectId: 'id:proj', kind: 'shell' });
  };
  start('agent-1');
  ev('workspaceStatusChanged', { workspaceId: folder.workspaceId, filesChanged: 3, insertions: 9, deletions: 11 });
  start('agent-2');

  const fleet = tiles(v);
  expect(fleet.map((a) => a.filesChanged)).toEqual([3, 3]);
  const changed = changedFolders(fleet);
  expect(changed).toHaveLength(1);
  expect(changed[0]?.shared).toBe(true);
  expect(changed[0]?.workspace).toBe('/work/proj');
  expect(changed[0]?.filesChanged).toBe(3);
});

it('lists a folder once however many agents share it, and only the chosen project', () => {
  const v = emptyView();
  let pos = 0;
  const ev = (body: string, value: object) => applyEvent(v, ++pos, { producerId: 'n', body, [body]: value } as Parameters<typeof applyEvent>[2]);
  ev('nodeOnline', { nodeId: 'n', hostname: 'blackview' });
  for (const [ws, project, agents] of [['directory:/a', 'id:a', ['agent-1', 'agent-2']], ['directory:/b', 'id:b', ['agent-3']]] as const) {
    for (const agentId of agents) {
      ev('workspaceRegistered', { workspaceId: ws, nodeId: 'n', projectId: project, path: ws.slice(10), gitRoot: ws.slice(10), filesChanged: 0 });
      ev('agentWorkspaceBound', { agentId, workspaceId: ws });
      ev('agentStarted', { agentId, nodeId: 'n', projectId: project, kind: 'shell' });
    }
    ev('workspaceStatusChanged', { workspaceId: ws, filesChanged: project === 'id:a' ? 1 : 4 });
  }
  expect(changedFolders(tiles(v)).map((a) => [a.workspace, a.filesChanged])).toEqual([['/b', 4], ['/a', 1]]);
  expect(changedFolders(tiles(v), 'id:a').map((a) => a.workspace)).toEqual(['/a']);
});

// ADR-0173 (t-5974 step 3): a shared folder's held work, from its machine's latest `WorkspaceHeldChanged`, beside its changed files;
// all zero clears it. Each of its two clocks says since when.
it('shows what a shared folder holds too long and clears it when its machine says it holds nothing', () => {
  const v = emptyView();
  let pos = 0;
  const ev = (body: string, value: object) => applyEvent(v, ++pos, { producerId: 'n', body, [body]: value } as Parameters<typeof applyEvent>[2]);
  ev('nodeOnline', { nodeId: 'n', hostname: 'blackview' });
  const ws = 'directory:/work/proj';
  for (const agentId of ['agent-1', 'agent-2']) {
    ev('workspaceRegistered', { workspaceId: ws, nodeId: 'n', projectId: 'id:proj', path: '/work/proj', gitRoot: '/work/proj', filesChanged: 0 });
    ev('agentWorkspaceBound', { agentId, workspaceId: ws });
    ev('agentStarted', { agentId, nodeId: 'n', projectId: 'id:proj', kind: 'shell' });
  }
  ev('workspaceStatusChanged', { workspaceId: ws, filesChanged: 5 });
  expect(tiles(v).map((a) => a.heldTooLong)).toEqual([undefined, undefined]);
  ev('workspaceHeldChanged', { workspaceId: ws, heldPaths: 3, firstPaths: ['a.rs'], oldestHeldMs: '9000', aheadCommits: 2, aheadSinceMs: '7000', thresholdMs: '7200000', agentIds: ['agent-1', 'agent-2'] });
  expect(tiles(v).map((a) => a.heldTooLong)).toEqual([{ files: 3, commits: 2, filesSinceMs: 9000, commitsSinceMs: 7000 }, { files: 3, commits: 2, filesSinceMs: 9000, commitsSinceMs: 7000 }]);
  // Another machine's event for a folder of the same path is not this one's.
  applyEvent(v, ++pos, { producerId: 'm', body: 'workspaceHeldChanged', workspaceHeldChanged: { workspaceId: ws, heldPaths: 9 } } as Parameters<typeof applyEvent>[2]);
  expect(tiles(v)[0]?.heldTooLong?.files).toBe(3);
  ev('workspaceHeldChanged', { workspaceId: ws, thresholdMs: '7200000', agentIds: ['agent-1'] });
  expect(tiles(v).map((a) => a.heldTooLong)).toEqual([undefined, undefined]);
});

// ADR-0176: a window that opens later shows a folder's held work at once, from the hub's snapshot (`Snapshot.workspace_held`).
it('shows a folder\'s held work from the snapshot, before its machine says it again', () => {
  const v = fromSnapshot({ pos: 3,
    nodes: [{ nodeId: 'n', hostname: 'blackview', online: true }],
    workspaces: [{ workspaceId: 'n/directory:/work/proj', nodeId: 'n', projectId: 'id:proj', path: '/work/proj', gitRoot: '/work/proj', filesChanged: 5 }],
    agents: [{ agentId: 'n/agent-1', nodeId: 'n', projectId: 'id:proj', kind: 'shell', state: 1 }],
    agentWorkspaces: [{ agentId: 'n/agent-1', workspaceId: 'n/directory:/work/proj' }],
    workspaceHeld: [
      { workspaceId: 'n/directory:/work/proj', heldPaths: 3, oldestHeldMs: 9000, aheadCommits: 0, thresholdMs: 7200000 },
      // A folder this window does not know is left alone.
      { workspaceId: 'n/directory:/elsewhere', heldPaths: 1, oldestHeldMs: 1 },
    ] });
  expect(tiles(v).map((a) => a.heldTooLong)).toEqual([{ files: 3, commits: 0, filesSinceMs: 9000 }]);
});

// t-14323: a second edit of a file that counts as changed already moves its lines, not the number of files; the panels read again then.
it("tells an agent's changes apart when only their lines or the last commit move", () => {
  const v = emptyView();
  let pos = 0;
  const ev = (body: string, value: object) => applyEvent(v, ++pos, { producerId: 'n', body, [body]: value } as Parameters<typeof applyEvent>[2]);
  const mark = (i: number) => tiles(v)[i]?.changesMark;
  const folder = { workspaceId: 'directory:/p', nodeId: 'n', projectId: 'id:p', path: '/p', gitRoot: '/p', branch: 'main', filesChanged: 0 };
  ev('nodeOnline', { nodeId: 'n', hostname: 'h' });
  ev('workspaceRegistered', folder);
  ev('agentWorkspaceBound', { agentId: 'agent-1', workspaceId: folder.workspaceId });
  ev('agentStarted', { agentId: 'agent-1', nodeId: 'n', projectId: 'id:p', kind: 'shell' });
  ev('checkoutDiscovered', { checkoutId: 'c', nodeId: 'n', projectId: 'id:p', path: '/q' });
  ev('worktreeCreated', { worktreeId: 't', checkoutId: 'c', path: '/q', branch: 'x' });
  ev('agentStarted', { agentId: 'agent-2', nodeId: 'n', projectId: 'id:p', kind: 'shell', worktreeId: 't' });
  const counts = [{ insertions: 1, deletions: 0, headCommit: 'a' }, { insertions: 2, deletions: 0, headCommit: 'a' }, { insertions: 2, deletions: 1, headCommit: 'a' }, { insertions: 2, deletions: 1, headCommit: 'b' }];
  const seen = counts.map((c) => {
    ev('workspaceStatusChanged', { workspaceId: folder.workspaceId, filesChanged: 1, ...c });
    ev('gitStatusChanged', { worktreeId: 't', filesChanged: 1, ...c });
    return [mark(0), mark(1)];
  });
  for (const i of [0, 1]) expect(new Set(seen.map((s) => s[i])).size).toBe(4);
  // A second agent registers the folder again: nothing moved.
  ev('workspaceRegistered', folder);
  expect(mark(0)).toBe(seen[3]?.[0]);
  // A fresh snapshot (the link was lost) can hold changes no event said: it moves the mark, one at the same position does not.
  const after = (at: number) => tiles(fromSnapshot({ pos: at, nodes: [{ nodeId: 'n', online: true }], agents: [{ agentId: 'n/agent-1', nodeId: 'n', running: true }],
    workspaces: [{ ...folder, workspaceId: 'n/w', filesChanged: 1 }], agentWorkspaces: [{ agentId: 'n/agent-1', workspaceId: 'n/w' }] }))[0]?.changesMark;
  expect(after(7)).toBeDefined();
  expect(after(7)).toBe(after(7));
  expect(after(8)).not.toBe(after(7));
});
