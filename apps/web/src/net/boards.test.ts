import { describe, expect, it } from 'vitest';
import { applyEvent, boards, fromSnapshot } from './view';

describe('board identity', () => {
  it('distinguishes equal folder names, while grouping copies of the same project', () => {
    const view = fromSnapshot({
      nodes: [{ nodeId: 'linux', hostname: 'Laptop' }, { nodeId: 'mac', hostname: 'Laptop' }],
      checkouts: [
        { checkoutId: 'linux/a', nodeId: 'linux', projectId: 'project-a', path: '/one/shared' },
        { checkoutId: 'mac/a', nodeId: 'mac', projectId: 'project-a', path: '/copy/shared' },
        { checkoutId: 'linux/b', nodeId: 'linux', projectId: 'project-b', path: '/two/shared' },
      ],
      tasks: [
        { taskId: 't-1', projectId: 'project-a', title: 'First project' },
        { taskId: 't-1', projectId: 'project-b', title: 'Second project' },
      ],
    });
    const result = boards(view);
    expect(result.map(board => board.project)).toEqual(['shared', 'shared']);
    expect(result.map(board => board.projectId)).toEqual(['project-a', 'project-b']);
    expect(result[0]?.folders).toEqual([
      { nodeId: 'linux', machine: 'Laptop', path: '/one/shared' },
      { nodeId: 'mac', machine: 'Laptop', path: '/copy/shared' },
    ]);
    expect(result[0]?.tasks.map(task => task.title)).toEqual(['First project']);
    expect(result[1]?.tasks.map(task => task.title)).toEqual(['Second project']);
  });

  it('keeps selected-folder leases on their project, deduplicating its checkout context', () => {
    const view = fromSnapshot({
      nodes: [{ nodeId: 'n', hostname: 'Machine' }],
      checkouts: [{ checkoutId: 'n/c', nodeId: 'n', projectId: 'git-project', path: '/repo' }],
      workspaces: [
        { workspaceId: 'n/w', nodeId: 'n', projectId: 'git-project', path: '/repo/src', gitRoot: '/repo' },
        { workspaceId: 'n/folder', nodeId: 'n', projectId: 'folder-project', path: '/notes' },
      ],
      agentWorkspaces: [{ agentId: 'n/a', workspaceId: 'n/w' }, { agentId: 'n/b', workspaceId: 'n/folder' }],
      agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'shell' }, { agentId: 'n/b', nodeId: 'n', kind: 'shell' }],
      leases: [
        { agentId: 'n/a', path: 'src/lib.rs', expiresAtMs: 9000 },
        { agentId: 'n/b', path: 'todo.txt', expiresAtMs: 9000 },
      ],
    });
    const result = boards(view);
    expect(result).toHaveLength(2);
    expect(result.find(board => board.projectId === 'git-project')).toMatchObject({
      project: 'repo', folders: [{ nodeId: 'n', machine: 'Machine', path: '/repo' }],
      leases: [{ path: 'src/lib.rs' }],
    });
    expect(result.find(board => board.projectId === 'folder-project')).toMatchObject({
      project: 'notes', folders: [{ nodeId: 'n', machine: 'Machine', path: '/notes' }],
      leases: [{ path: 'todo.txt' }],
    });
  });

  it('uses the same lease row for alternate spellings in snapshots and events', () => {
    const view = fromSnapshot({ leases: [{ agentId: 'n/a', path: 'Src/Σ.rs', expiresAtMs: 100 }] });
    applyEvent(view, 1, {
      producerId: 'hub', body: 'leaseGranted',
      leaseGranted: { agentId: 'n/a', path: 'src/ς.rs', expiresAtMs: 120 },
    });
    expect([...view.leases.values()]).toEqual([{ agentId: 'n/a', path: 'src/ς.rs', expiresAtMs: 120 }]);
    applyEvent(view, 2, {
      producerId: 'hub', body: 'leaseReleased',
      leaseReleased: { agentId: 'n/a', path: 'SRC/σ.rs' },
    });
    expect(view.leases.size).toBe(0);
  });

  it('uses the core lease comparison key for NFC and NFD spellings', () => {
    const agentId = 'n/a';
    const composed = 'Docs/CafÉ/Σ.rs';
    const decomposed = 'docs/cafe\u0301/ς.rs';
    const view = fromSnapshot({ leases: [{ agentId, path: composed, expiresAtMs: 100 }] });
    applyEvent(view, 1, {
      producerId: 'hub', body: 'leaseGranted',
      leaseGranted: { agentId, path: decomposed, expiresAtMs: 102 },
    });
    expect([...view.leases.entries()]).toEqual([
      ['n/a\u0000docs/café/σ.rs', { agentId, path: decomposed, expiresAtMs: 102 }],
    ]);
    applyEvent(view, 2, {
      producerId: 'hub', body: 'leaseReleased',
      leaseReleased: { agentId, path: 'DOCS/CAFÉ/σ.rs' },
    });
    expect(view.leases.size).toBe(0);
  });

  it('retains an unknown project identity until its folder facts arrive', () => {
    const view = fromSnapshot({ tasks: [{ taskId: 't-1', projectId: 'unseen-project', title: 'Pending context' }] });
    expect(boards(view)[0]).toMatchObject({ projectId: 'unseen-project', project: 'unseen-project', folders: [] });
    expect(view.checkouts.size).toBe(0);
    expect(view.workspaces.size).toBe(0);
  });

  it('keeps the checkout name when an isolated workspace sorts before it', () => {
    const view = fromSnapshot({
      checkouts: [{ checkoutId: 'z/c', nodeId: 'z', projectId: 'p', path: '/repos/shop' }],
      workspaces: [{ workspaceId: 'a/w', nodeId: 'a', projectId: 'p', path: '/agents/session-1', gitRoot: '/agents/session-1' }],
      tasks: [{ taskId: 't-1', projectId: 'p', title: 'Keep the repository name' }],
    });
    expect(boards(view)[0]?.project).toBe('shop');
  });

  it('groups 500 selected-directory sessions into 50 boards with two checkout contexts each', () => {
    const workspaces = Array.from({ length: 500 }, (_, i) => ({
      workspaceId: `w${i}`, nodeId: `node-${i % 2}`, projectId: `p${Math.floor(i / 10)}`,
      path: `/repos/p${Math.floor(i / 10)}/session-${i}`, gitRoot: `/repos/p${Math.floor(i / 10)}`,
    }));
    const view = fromSnapshot({
      workspaces,
      agents: workspaces.map((w, i) => ({ agentId: `a${i}`, nodeId: w.nodeId, kind: 'shell' })),
      agentWorkspaces: workspaces.map((w, i) => ({ agentId: `a${i}`, workspaceId: w.workspaceId })),
      leases: workspaces.map((_, i) => ({ agentId: `a${i}`, path: `file-${i}`, expiresAtMs: 9000 })),
    });
    for (let i = 0; i < 10; i++) boards(view);
    const samples = Array.from({ length: 50 }, () => {
      const start = performance.now();
      const result = boards(view);
      const elapsed = performance.now() - start;
      expect(result).toHaveLength(50);
      expect(result.every(board => board.folders.length === 2 && board.leases.length === 10)).toBe(true);
      return elapsed;
    }).sort((a, b) => a - b);
    console.info(`Board projection: 500 agents, 50 projects, 50 samples, p95 ${samples[47]?.toFixed(2)} ms (projection only).`);
  });

  it('does not list an isolated working copy as a folder of its board', () => {
    const view = fromSnapshot({
      nodes: [{ nodeId: 'n', hostname: 'Machine' }],
      checkouts: [{ checkoutId: 'n/c', nodeId: 'n', projectId: 'p', path: '/repo' }],
      tasks: [{ taskId: 't', projectId: 'p', title: 'T' }],
      workspaces: [{ workspaceId: 'n/wt', nodeId: 'n', projectId: 'p', path: '/wt/copy', gitRoot: '/wt/copy', managedWorktree: true }],
    });
    expect(boards(view)[0]?.folders.map(f => f.path)).toEqual(['/repo']);
  });
});

import { bytesLabel } from './view';
describe('bytesLabel', () => {
  it('writes memory the way people read it', () => {
    expect(bytesLabel(0)).toBe('');
    expect(bytesLabel(512)).toBe('512 B');
    expect(bytesLabel(1536 * 1024 * 1024)).toBe('1.5 GB');
    expect(bytesLabel(20 * 1024 * 1024)).toBe('20 MB');
  });
});

import { tiles } from './view';
describe('closed agents', () => {
  it('are told apart from running ones, with how they ended', () => {
    const view = fromSnapshot({ nodes: [{ nodeId: 'n', hostname: 'M' }], agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'claude-code', running: true }] });
    applyEvent(view, 5, { producerId: 'n', body: 'agentExited', agentExited: { agentId: 'a', exitCode: 2 } } as never);
    const t = tiles(view)[0];
    expect(t?.closed).toBe(true);
    expect(t?.exitCode).toBe(2);
    expect(t?.state).toBe('finished');
  });
});

describe('forgotten agents', () => {
  it('leave the view when the hub says it forgot them', () => {
    const view = fromSnapshot({ nodes: [{ nodeId: 'n', hostname: 'M' }], agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'shell', running: false }] });
    expect(tiles(view)).toHaveLength(1);
    applyEvent(view, 6, { producerId: 'hub', body: 'agentForgotten', agentForgotten: { agentId: 'n/a' } } as never);
    expect(tiles(view)).toHaveLength(0);
  });
});

import { childPath } from './directory';
describe('childPath', () => {
  it('joins with the separator the machine uses', () => {
    expect(childPath('/home/dev', 'code')).toBe('/home/dev/code');
    expect(childPath('/', 'etc')).toBe('/etc');
    expect(childPath('C:\\Users\\dev', 'code')).toBe('C:\\Users\\dev\\code');
    expect(childPath('C:\\', 'Users')).toBe('C:\\Users');
  });
});

describe('a closed agent is finished', () => {
  it('whatever state its machine lost it in', () => {
    const view = fromSnapshot({ nodes: [{ nodeId: 'n', hostname: 'M' }], agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'shell', state: 2, running: false }] });
    expect(tiles(view)[0]?.state).toBe('finished');
  });
});

it('lists a registered project before its first task or file lock', () => {
  const view = fromSnapshot({ checkouts: [{ checkoutId: 'c', projectId: 'p', nodeId: 'machine', path: '/work/repo' }] });
  expect(boards(view)).toEqual([{
    machineIds: [], projectId: 'p', project: 'repo', folders: [{ nodeId: 'machine', machine: 'machine', path: '/work/repo' }], tasks: [], leases: [],
  }]);
});


it('prefers the inspected workspace identity without hiding tasks recorded under the checkout identity', () => {
  const checkout = { checkoutId: 'c', projectId: 'git-id', nodeId: 'm', path: '/work/repo' };
  const workspace = { workspaceId: 'w', projectId: 'portable-id', nodeId: 'm', gitRoot: '/work/repo', path: '/work/repo/subdir' };
  const snapshot = { checkouts: [checkout], workspaces: [workspace] };
  expect(boards(fromSnapshot(snapshot)).map(board => board.projectId)).toEqual(['portable-id']);
  const withLegacyTask = fromSnapshot({ ...snapshot, tasks: [{ projectId: 'git-id', taskId: '1', title: 'Existing task' }] });
  const existingBoard = boards(withLegacyTask).find(board => board.projectId === 'git-id');
  expect(existingBoard).toMatchObject({ folders: [{ path: '/work/repo' }], tasks: [{ title: 'Existing task' }] });
});

// The maintainer (2026-12-02): agents in worktrees must read as the same project. A worktree the node made for one agent is named
// after that agent; the agent's project is still the folder people opened, on the same machine first.
describe('an agent in a worktree the node made', () => {
  it("shows its project's name, not its worktree's folder", () => {
    const view = fromSnapshot({
      nodes: [{ nodeId: 'n', hostname: 'Laptop' }, { nodeId: 'm', hostname: 'Mac' }],
      checkouts: [{ checkoutId: 'm/c', nodeId: 'm', projectId: 'p', path: '/Users/me/Agora-mac' }],
      workspaces: [
        { workspaceId: 'n/main', nodeId: 'n', projectId: 'p', path: '/home/me/agora', gitRoot: '/home/me/agora' },
        { workspaceId: 'n/wt', nodeId: 'n', projectId: 'p', path: '/home/me/.agora/worktrees/codex-1a2', gitRoot: '/home/me/.agora/worktrees/codex-1a2', branch: 'agent/codex-1a2', managedWorktree: true },
        { workspaceId: 'm/wt', nodeId: 'm', projectId: 'p', path: '/Users/me/.agora/worktrees/shell-9f0', gitRoot: '/Users/me/.agora/worktrees/shell-9f0', managedWorktree: true },
        { workspaceId: 'n/lone', nodeId: 'n', projectId: 'q', path: '/home/me/.agora/worktrees/codex-777', gitRoot: '/home/me/.agora/worktrees/codex-777', managedWorktree: true },
      ],
      agents: [
        { agentId: 'n/a', nodeId: 'n', kind: 'codex', running: true },
        { agentId: 'n/b', nodeId: 'n', kind: 'codex', running: true },
        { agentId: 'm/c', nodeId: 'm', kind: 'shell', running: true },
        { agentId: 'n/d', nodeId: 'n', kind: 'codex', running: true },
      ],
      agentWorkspaces: [
        { agentId: 'n/a', workspaceId: 'n/main' }, { agentId: 'n/b', workspaceId: 'n/wt' },
        { agentId: 'm/c', workspaceId: 'm/wt' }, { agentId: 'n/d', workspaceId: 'n/lone' },
      ],
    });
    const byId = new Map(tiles(view).map((t) => [t.id, t]));
    expect(byId.get('n/a')?.project).toBe('agora');
    // The worktree keeps its own folder and branch; only the project it belongs to is named after the project.
    expect([byId.get('n/b')?.project, byId.get('n/b')?.workspace, byId.get('n/b')?.branch]).toEqual(['agora', '/home/me/.agora/worktrees/codex-1a2', 'agent/codex-1a2']);
    // Another machine's own name for the project.
    expect(byId.get('m/c')?.project).toBe('Agora-mac');
    // No other folder of the project is known: the worktree's own name, as before.
    expect(byId.get('n/d')?.project).toBe('codex-777');
    expect(new Set([byId.get('n/a')?.projectId, byId.get('n/b')?.projectId, byId.get('m/c')?.projectId])).toEqual(new Set(['p']));
  });
});

it('shows an archived dependency and removes the archived card on hub events', () => {
  const view = fromSnapshot({
    tasks: [
      { projectId: 'p', taskId: 't-1', title: 'Prep' },
      { projectId: 'p', taskId: 't-2', title: 'Work', fields: { waitsOnArchived: false } },
    ],
  });
  const visible = () => boards(view).flatMap(board => board.tasks);
  const fields = (producerId: string, taskId: string, value: { archived?: boolean; waitsOnArchived?: boolean }) => ({
    producerId, body: 'taskFieldsChanged' as const, taskFieldsChanged: { projectId: 'p', taskId, fields: value },
  });
  applyEvent(view, 1, fields('alpha', 't-1', { archived: true }));
  expect(visible()).toHaveLength(2);
  applyEvent(view, 2, fields('hub', 't-1', { archived: true }));
  applyEvent(view, 3, fields('hub', 't-2', { waitsOnArchived: true }));
  expect(visible()).toMatchObject([{ id: 'p/t-2', waitsOnArchived: true }]);
  applyEvent(view, 4, {
    producerId: 'hub', body: 'taskChanged', taskChanged: { projectId: 'p', taskId: 't-1', title: 'Prep' },
  });
  applyEvent(view, 5, fields('hub', 't-2', { waitsOnArchived: false }));
  expect(visible().find(task => task.id === 'p/t-2')?.waitsOnArchived).toBeUndefined();
  expect(visible()).toHaveLength(2);
});
