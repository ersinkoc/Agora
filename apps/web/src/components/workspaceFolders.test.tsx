// @vitest-environment jsdom
// ADR-0064 Amendment B (t-10726): a machine's clean-up also offers the build output of the selected folders agents work in. Each folder
// is its own dry run (one the machine does not know is left out, not the whole list); none is ticked at first; only the ticked folders'
// paths go, with build output only; a folder an agent works in says so and cannot be ticked; a closed agent's own removal asks nothing.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { folderOffer, selectedFolders, canCleanSelected, MAX_SELECTED_FOLDERS, type Workspace, type WorkspaceOutcome } from '../net/workspaces';
import { WorkspaceCleanup, type WorkspaceActions } from './WorkspaceCleanup';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const GB = 1024 ** 3;
const out = (path: string, action: string, over: Partial<WorkspaceOutcome> = {}): WorkspaceOutcome =>
  ({ path, action, state: '', reason: '', removed: [], freedBytes: 0, ...over });
const ANSWERS: Record<string, WorkspaceOutcome[]> = {
  '/src/app': [out('/src/app', 'would-remove', { removed: ['target', 'node_modules'], freedBytes: 3 * GB })],
  '/src/site': [out('/src/site', 'kept', { state: 'in-use' })],
  '/src/clean': [out('/src/clean', 'would-remove')],
};
const leftover: Workspace = { path: '/w/codex-3', branch: 'agent/codex-3', state: 'left-behind', reason: 'changes', freeSinceMs: 1, untilMs: 0,
  sizeBytes: GB, sizeTruncated: false, buildOutputBytes: GB, needed: [] };

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); document.body.innerHTML = ''; });

const settle = async () => { await act(async () => { await new Promise((r) => setTimeout(r, 0)); }); };
const text = () => document.body.textContent?.replace(/[⁨⁩]/g, '') ?? '';
const button = (name: RegExp) => [...document.querySelectorAll('button')].find((b) => name.test(b.textContent ?? '')) as HTMLButtonElement | undefined;
const actionsWith = (list: Workspace[], folders: string[]) => {
  const preview = vi.fn(async (_n: string, path: string) => {
    const a = ANSWERS[path];
    if (!a) throw { code: 'workspace.unknown' };
    return a;
  });
  const clean = vi.fn(async (_n: string, paths: string[], _b: boolean): Promise<WorkspaceOutcome[]> =>
    paths.map((path) => out(path, 'build-output-removed', { removed: ['target'], freedBytes: path === '/src/app' ? 3 * GB : GB })));
  const actions: WorkspaceActions = { list: async () => list, clean, folders: () => folders, preview };
  return { actions, preview, clean };
};

describe('the build output of the folders agents work in', () => {
  it('asks about each folder alone, leaves out one the machine does not know, and offers the rest unticked', async () => {
    const { actions, preview, clean } = actionsWith([], ['/src/app', '/src/gone', '/src/site', '/src/clean']);
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={actions} onClose={() => {}} />));
    await settle();
    expect(preview.mock.calls.map((c) => c[1])).toEqual(['/src/app', '/src/gone', '/src/site', '/src/clean']);
    const shown = text();
    // The unknown folder and the one with nothing to remove are not listed; the machine's own listing is empty, yet the dialog offers.
    expect(shown).toContain('Folders agents work in (2)');
    expect(shown).not.toContain('keeps no workspaces');
    expect(shown).toContain('target, node_modules would go');
    expect(shown).toContain('An agent works there');
    expect(document.querySelectorAll('[data-workspace-folder]')).toHaveLength(2);
    const boxes = [...document.querySelectorAll<HTMLInputElement>('[data-workspace-folders] input[type=checkbox]')];
    expect(boxes.map((b) => b.checked)).toEqual([false]);
    // Nothing ticked and no worktree build output: nothing to clean, so no button.
    expect(button(/^Clean build output/)).toBeUndefined();
    act(() => boxes[0]!.click());
    expect(button(/^Clean build output/)?.textContent).toContain('3.0 GB');
    act(() => button(/^Clean build output/)!.click());
    await settle();
    expect(clean).toHaveBeenCalledWith('node-a', ['/src/app'], true);
    expect(text()).toContain('Done. 3.0 GB freed.');
  });

  it('cleans a ticked folder together with the worktrees\' build output, and never removes a folder', async () => {
    const { actions, clean } = actionsWith([leftover], ['/src/app']);
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={actions} onClose={() => {}} />));
    await settle();
    expect(button(/^Clean build output/)?.textContent).toContain('1.0 GB');
    act(() => document.querySelector<HTMLInputElement>('[data-workspace-folders] input[type=checkbox]')!.click());
    expect(button(/^Clean build output/)?.textContent).toContain('4.0 GB');
    // The red removal names only the machine's own workspaces: a folder is never in it.
    expect(button(/^Remove/)).toBeUndefined();
    act(() => button(/^Clean build output/)!.click());
    await settle();
    expect(clean).toHaveBeenCalledTimes(1);
    expect(clean).toHaveBeenCalledWith('node-a', ['/w/codex-3', '/src/app'], true);
  });

  it('says it is asking, then that the machine keeps nothing when no folder has anything to offer', async () => {
    let answer: (v: WorkspaceOutcome[]) => void = () => {};
    const actions: WorkspaceActions = { list: async () => [], clean: vi.fn(), folders: () => ['/src/clean'],
      preview: () => new Promise((r) => { answer = r; }) };
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={actions} onClose={() => {}} />));
    await settle();
    expect(text()).toContain('Asking laptop');
    await act(async () => { answer(ANSWERS['/src/clean']!); await new Promise((r) => setTimeout(r, 0)); });
    expect(text()).toContain('laptop keeps no workspaces of ended agents.');
  });

  it('asks nothing about folders for a closed agent\'s own workspace, nor where the window has no dry run', async () => {
    const { actions, preview } = actionsWith([leftover], ['/src/app']);
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-a', name: 'laptop' }} actions={actions} only={{ branch: 'agent/codex-3', folder: '/w/codex-3' }} onClose={() => {}} />));
    await settle();
    expect(preview).not.toHaveBeenCalled();
    expect(document.querySelector('[data-workspace-folders]')).toBeNull();
    act(() => root.render(<WorkspaceCleanup machine={{ id: 'node-b', name: 'desk' }} actions={{ list: async () => [leftover], clean: vi.fn() }} onClose={() => {}} />));
    await settle();
    expect(document.querySelector('[data-workspace-folders]')).toBeNull();
    expect(text()).not.toContain('Asking about the folders');
  });
});

describe('which folders are asked about', () => {
  const w = (nodeId: string, path: string, gitRoot: string, managed: boolean) => ({ nodeId, path, gitRoot, managed });
  it('takes the machine\'s own selected folders by their Git top, once each, never a worktree it made', () => {
    expect(selectedFolders([
      w('a', '/src/app/crates/x', '/src/app', false),
      w('a', '/src/app', '/src/app', false),
      w('a', '/notes', '', false),
      w('a', '/home/u/.agora/worktrees/claude-1', '/home/u/.agora/worktrees/claude-1', true),
      w('b', '/src/other', '/src/other', false),
    ], 'a')).toEqual(['/notes', '/src/app']);
    const many = Array.from({ length: 12 }, (_, i) => w('a', `/f/${String(i).padStart(2, '0')}`, '', false));
    expect(selectedFolders(many, 'a')).toHaveLength(MAX_SELECTED_FOLDERS);
  });
  it('only where the machine takes them and is online', () => {
    expect(canCleanSelected({ online: true, capabilities: ['workspaces.v1', 'workspaces.selected.v1'] })).toBe(true);
    expect(canCleanSelected({ online: true, capabilities: ['workspaces.v1'] })).toBe(false);
    expect(canCleanSelected({ online: false, capabilities: ['workspaces.v1', 'workspaces.selected.v1'] })).toBe(false);
  });
  it('reads a dry run: what would go, why it stays, or nothing', () => {
    expect(folderOffer('/src/app', ANSWERS['/src/app']!)).toEqual({ path: '/src/app', removed: ['target', 'node_modules'], bytes: 3 * GB });
    expect(folderOffer('/src/site', ANSWERS['/src/site']!)).toEqual({ path: '/src/site', removed: [], bytes: 0, keptKey: 'workspaces-kept-in-use' });
    expect(folderOffer('/src/clean', ANSWERS['/src/clean']!)).toBeUndefined();
    expect(folderOffer('/src/x', [])).toBeUndefined();
    // The machine answers by the Git top it removed from, which may differ from the folder named.
    expect(folderOffer('/src/app/sub', ANSWERS['/src/app']!)?.path).toBe('/src/app');
  });
});
