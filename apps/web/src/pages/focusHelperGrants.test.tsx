// @vitest-environment jsdom
// t-6434 (RM-21): an agent's "more like this" helper permission, with Revoke, in the agent's full view (Focus), as in its layout pane.
// Before, the full view never showed it, so the owner could not end a permission there before it was used up (Windows run at 0.3.67).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { HelperGrant } from '../components/HelperGrants';
import { Focus } from './Focus';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const agent = (over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: 'n/a1', name: 'rm-acp · sky', accent: '#fff', machine: 'm', machineId: 'n', workspace: '/w', state: 'idle', preview: '', terminal: false, ...over });
const grant: HelperGrant = { id: 'ap-1', kind: 'rm-helper', folder: '/w/proj', remaining: 2 };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });
const grantsShown = () => host.querySelector('[aria-label="Helper permissions"]');

describe("an agent's full view", () => {
  it('shows what it may still start without asking, and Revoke ends it', async () => {
    let live = [grant];
    const helperGrants = vi.fn(async () => live);
    const revokeGrant = vi.fn(async () => { live = []; });
    const a = agent();
    act(() => root.render(<Focus agent={a} helperGrants={helperGrants} revokeGrant={revokeGrant} helpers={1} onBack={() => {}} />));
    await flush();
    expect(helperGrants).toHaveBeenCalledWith(a);
    expect(grantsShown()?.textContent).toContain('Can still start 2 rm-helper without asking in');
    expect(grantsShown()?.textContent).toContain('/w/proj');
    const revoke = [...host.querySelectorAll('button')].find((b) => b.textContent === 'Revoke');
    await act(async () => revoke?.click());
    await flush();
    expect(revokeGrant).toHaveBeenCalledWith(a, grant);
    expect(grantsShown()).toBeNull();
  });

  it('shows none for an agent that ended, or where the window cannot end one', async () => {
    const helperGrants = vi.fn(async () => [grant]);
    act(() => root.render(<Focus agent={agent({ closed: true })} helperGrants={helperGrants} revokeGrant={vi.fn()} onBack={() => {}} />));
    await flush();
    expect(grantsShown()).toBeNull();
    act(() => root.render(<Focus agent={agent()} helperGrants={helperGrants} onBack={() => {}} />));
    await flush();
    expect(grantsShown()).toBeNull();
    expect(helperGrants).not.toHaveBeenCalled();
  });
});
