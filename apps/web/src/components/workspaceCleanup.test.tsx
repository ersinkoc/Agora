// @vitest-environment jsdom
// ADR-0064 decisions 3 and 4: the window's clean-up of one machine's workspaces. It lists what may go (picked by default) and what stays
// with its reason, sends exactly the paths picked, offers the build output on its own, says what was freed, and words a refusal.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { Workspace, WorkspaceOutcome } from '../net/workspaces';
import { WorkspaceCleanup, type WorkspaceActions } from './WorkspaceCleanup';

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
});
