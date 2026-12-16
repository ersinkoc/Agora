// @vitest-environment jsdom
// ADR-0064 decisions 3 and 4: the window's clean-up of one machine's workspaces. It lists what may go (picked by default) and what stays
// with its reason, sends exactly the paths picked, offers the build output on its own, says what was freed, and words a refusal.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { agentWorkspace, type Workspace, type WorkspaceOutcome } from '../net/workspaces';
import { WorkspaceCleanup, type WorkspaceActions } from './WorkspaceCleanup';
import { ClosedSummary } from './ClosedSummary';
import type { AgentTileModel } from '../model';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const ws = (path: string, state: string, over: Partial<Workspace> = {}): Workspace => ({
  path, branch: `agent/${path.split('/').pop()}`, state, reason: '', freeSinceMs: 1, untilMs: 0, sizeBytes: 2 * 1024 * 1024, sizeTruncated: false,
  buildOutputBytes: 0, needed: [], ...over,
});
const LISTING: Workspace[] = [
  ws('/w/claude-1', 'cleanable'),
  ws('/w/codex-2', 'waiting', { untilMs: 9 }),
  ws('/w/codex-3', 'left-behind', { reason: 'changes', buildOutputBytes: 300 * 1024 * 1024 }),
  ws('/w/claude-4', 'in-use', { buildOutputBytes: 50 * 1024 * 1024 }),
];

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });

const settle = async () => { await act(async () => { await new Promise((r) => setTimeout(r, 0)); }); };
const text = () => document.body.textContent?.replace(/[⁨⁩]/g, '') ?? '';
const button = (name: RegExp) => [...document.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '')) as HTMLButtonElement | undefined;
const open = async (actions: WorkspaceActions, onClose = () => {}) => {
  act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={actions} onClose={onClose} />));
  await settle();
};

describe('the workspace clean-up', () => {
  it('lists what may go and what stays with its reason, and removes exactly the paths picked', async () => {
    const clean = vi.fn(async (_node: string, paths: string[]): Promise<WorkspaceOutcome[]> =>
      paths.map((path) => ({ path, action: 'removed', state: '', reason: '', removed: [], freedBytes: 2 * 1024 * 1024 })));
    await open({ list: async () => LISTING, clean });
    const shown = text();
    expect(shown).toContain('Clean up workspaces on laptop');
    expect(shown).toContain('Can go (2)');
    expect(shown).toContain('Stay (2)');
    expect(shown).toContain('Has changes that are not committed');
    expect(shown).toContain('An agent works there');
    expect(shown).not.toContain('/w/');
    // Both that may go are picked; leaving one out changes what is sent and what the button says.
    expect(button(/^Remove 2 workspaces/)?.textContent).toContain('4');
    const boxes = [...document.querySelectorAll<HTMLInputElement>('input[type=checkbox]')];
    expect(boxes.map((b) => b.checked)).toEqual([true, true]);
    act(() => boxes[1]!.click());
    act(() => button(/^Remove 1 workspace/)!.click());
    await settle();
    expect(clean).toHaveBeenCalledWith('node-a', ['/w/claude-1'], false);
    expect(text()).toContain('Done. 2.0 MB freed.');
  });

  it('cleans only the build output of those not picked and not in use', async () => {
    const clean = vi.fn(async (_n: string, paths: string[]): Promise<WorkspaceOutcome[]> =>
      paths.map((path) => ({ path, action: 'build-output-removed', state: '', reason: '', removed: ['target'], freedBytes: 300 * 1024 * 1024 })));
    await open({ list: async () => LISTING, clean });
    act(() => button(/^Clean build output/)!.click());
    await settle();
    expect(clean).toHaveBeenCalledWith('node-a', ['/w/codex-3'], true);
    expect(text()).toContain('freed');
  });

  it('says why when the machine cannot list or clean, and that a machine keeps nothing', async () => {
    await open({ list: async () => { throw { code: 'protocol.capability_missing' }; }, clean: async () => [] });
    expect(text()).toContain('older Agora');
    act(() => root.render(<></>));
    await open({ list: async () => [], clean: async () => [] });
    expect(text()).toContain('laptop keeps no workspaces of ended agents.');
    expect(button(/^Remove/)).toBeUndefined();
  });

  it('keeps the safe answer first and closes on it', async () => {
    const onClose = vi.fn();
    await open({ list: async () => LISTING, clean: async () => [] }, onClose);
    const buttons = [...document.querySelectorAll('[role=alertdialog] button')].map((b) => b.textContent);
    expect(buttons[0]).toBe('Keep them');
    act(() => button(/^Keep them$/)!.click());
    expect(onClose).toHaveBeenCalled();
  });

  it('for a closed agent shows only its own workspace, or says the machine did not make one', async () => {
    const clean = vi.fn(async (_n: string, paths: string[]): Promise<WorkspaceOutcome[]> =>
      paths.map((path) => ({ path, action: 'removed', state: '', reason: '', removed: [], freedBytes: 1 })));
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={{ list: async () => LISTING, clean }} only={{ branch: 'agent/claude-1', folder: '/w/claude-1' }} onClose={() => {}} />));
    await settle();
    expect(text()).toContain('Can go (1)');
    expect(text()).not.toContain('codex-2');
    act(() => button(/^Remove 1 workspace/)!.click());
    await settle();
    expect(clean).toHaveBeenCalledWith('node-a', ['/w/claude-1'], false);
    act(() => root.render(<></>));
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={{ list: async () => LISTING, clean }} only={{ branch: 'main', folder: '/w/elsewhere' }} onClose={() => {}} />));
    await settle();
    expect(text()).toContain('did not make this agent');
    expect(button(/^Remove/)).toBeUndefined();
  });

  it('offers Remove workspace on a closed agent only when the window can do it', () => {
    const agent = { id: 'a1', name: 'claude · teal', kind: 'claude', accent: 'var(--agent-teal)', machine: 'laptop', machineId: 'node-a', workspace: '/w/claude-1', state: 'finished', preview: '', closed: true, branch: 'agent/claude-1' } as unknown as AgentTileModel;
    act(() => root.render(<ClosedSummary agent={agent} now={2} onDismiss={() => {}} />));
    expect(button(/^Remove workspace/)).toBeUndefined();
    const open = vi.fn();
    act(() => root.render(<ClosedSummary agent={agent} now={2} onDismiss={() => {}} onRemoveWorkspace={open} />));
    act(() => button(/^Remove workspace/)!.click());
    expect(open).toHaveBeenCalled();
  });

  it('finds a closed agent\'s workspace only by its exact folder and branch (two repositories, one branch name)', () => {
    const twoRepos: Workspace[] = [
      ws('/home/dev/.agora/worktrees/claude-1a2', 'cleanable', { branch: 'agent/claude-1a2' }),
      ws('/home/dev/other/.agora/worktrees/claude-1a2', 'cleanable', { branch: 'agent/claude-1a2' }),
    ];
    // The exact folder decides between the two.
    expect(agentWorkspace(twoRepos, { branch: 'agent/claude-1a2', folder: '/home/dev/other/.agora/worktrees/claude-1a2' }).map((w) => w.path))
      .toEqual(['/home/dev/other/.agora/worktrees/claude-1a2']);
    // Not exactly its folder: nothing, even when only one path with that folder name and branch exists (the agent's own may be gone,
    // and another repository's worktree has the same branch and name).
    expect(agentWorkspace(twoRepos, { branch: 'agent/claude-1a2', folder: '/private/home/dev/.agora/worktrees/claude-1a2' })).toEqual([]);
    const unrelated = [ws('/home/dev/other/.agora/worktrees/codex-2', 'cleanable', { branch: 'agent/codex-2' })];
    expect(agentWorkspace(unrelated, { branch: 'agent/codex-2', folder: '/home/dev/.agora/worktrees/codex-2' })).toEqual([]);
    // The right folder on another branch, a missing branch or folder: none.
    expect(agentWorkspace(unrelated, { branch: 'agent/other', folder: '/home/dev/other/.agora/worktrees/codex-2' })).toEqual([]);
    expect(agentWorkspace(unrelated, { branch: '', folder: '/home/dev/other/.agora/worktrees/codex-2' })).toEqual([]);
    expect(agentWorkspace(unrelated, { branch: 'agent/codex-2', folder: '' })).toEqual([]);
  });

  it('in the dialog, the other repository\'s workspace on the same branch is never shown or sent', async () => {
    const twoRepos: Workspace[] = [
      ws('/r1/wt/claude-9', 'cleanable', { branch: 'agent/claude-9' }),
      ws('/r2/wt/claude-9', 'cleanable', { branch: 'agent/claude-9' }),
    ];
    const clean = vi.fn(async (_n: string, paths: string[]): Promise<WorkspaceOutcome[]> =>
      paths.map((path) => ({ path, action: 'removed', state: '', reason: '', removed: [], freedBytes: 1 })));
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={{ list: async () => twoRepos, clean }} only={{ branch: 'agent/claude-9', folder: '/r2/wt/claude-9' }} onClose={() => {}} />));
    await settle();
    expect(text()).toContain('Can go (1)');
    act(() => button(/^Remove 1 workspace/)!.click());
    await settle();
    expect(clean).toHaveBeenCalledWith('node-a', ['/r2/wt/claude-9'], false);
  });

  it('sends one clean-up for two presses at once, and drops a late answer for an agent no longer asked about', async () => {
    let finish: (o: WorkspaceOutcome[]) => void = () => {};
    const clean = vi.fn(() => new Promise<WorkspaceOutcome[]>((r) => { finish = r; }));
    await open({ list: async () => LISTING, clean });
    act(() => {
      button(/^Remove 2 workspaces/)!.click();
      button(/^Clean build output/)!.click();
    });
    expect(clean).toHaveBeenCalledTimes(1);
    await act(async () => { finish([]); });
    act(() => root.render(<></>));
    // The first listing answers after the second was asked: only the second is shown.
    let first: (l: Workspace[]) => void = () => {};
    const list = vi.fn().mockImplementationOnce(() => new Promise<Workspace[]>((r) => { first = r; })).mockImplementation(async () => [ws('/w/b', 'cleanable', { branch: 'agent/b' })]);
    const actions = { list, clean: async () => [] };
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={actions} only={{ branch: 'agent/a', folder: '/w/a' }} onClose={() => {}} />));
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={actions} only={{ branch: 'agent/b', folder: '/w/b' }} onClose={() => {}} />));
    await settle();
    await act(async () => { first([ws('/w/a', 'cleanable', { branch: 'agent/a' })]); });
    await settle();
    expect(text()).toContain('b');
    expect(document.body.textContent).not.toMatch(/\ba\b.*branch agent\/a/);
    expect(text()).toContain('branch agent/b');
    expect(text()).not.toContain('branch agent/a');
  });

  it('resets busy and ignores stale clean answers when machine changes mid-flight', async () => {
    let resolveA!: (v: WorkspaceOutcome[]) => void;
    const clean = vi.fn().mockImplementationOnce(() => new Promise<WorkspaceOutcome[]>((r) => { resolveA = r; }))
      .mockResolvedValueOnce([{ path: '/w/b', action: 'removed', state: 'cleanable', reason: '', removed: [], freedBytes: 2048 }]);
    const actions = { list: async (n: string) => [ws(`/w/${n === 'node-a' ? 'a' : 'b'}`, 'cleanable')], clean };
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={actions} onClose={() => {}} />));
    await settle();
    act(() => { button(/Remove/)!.click(); });
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-b', name: 'desktop' }} actions={actions} onClose={() => {}} />));
    await settle();
    expect(button(/Remove/)!.disabled).toBe(false);
    await act(async () => { resolveA([{ path: '/w/a', action: 'removed', state: 'cleanable', reason: '', removed: [], freedBytes: 1024 }]); });
    expect(document.querySelector('input[type="checkbox"]')).not.toBeNull();
    await act(async () => { button(/Remove/)!.click(); });
    expect(clean).toHaveBeenLastCalledWith('node-b', ['/w/b'], false);
    expect(text()).toContain('2.0 KB');
  });
});
