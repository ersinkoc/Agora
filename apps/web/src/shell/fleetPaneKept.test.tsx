// @vitest-environment jsdom
// agora-ac's n1 on t-3703 S5: in the window shell Home is a place of its own, so a stored agents-overview (Home) pane is not drawn, but
// it stays in the saved workspace: `agora.shell=off` brings the old frame back with it.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { workspaceOf } from '../layout/engine';
import { forgetLoaded, loadWorkspace, saveWorkspace } from '../layout/store';
import { LAYOUT_VERSION, panesOf } from '../layout/tree';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent = (id: string): AgentTileModel =>
  ({ id, name: `claude · ${id}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'working', preview: '', terminal: true });
const agents = ['n1/a', 'n1/b'].map(agent);

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  localStorage.clear();
  localStorage.setItem('agora.shell.place', 'agents');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  forgetLoaded();
  localStorage.clear();
  vi.useRealTimers();
});

const draw = (shell: boolean) => act(() => root.render(<Console agents={agents} machines={[]} approvals={[]} messages={[]} terminalFor={() => demoSource('x')}
  onOpen={() => {}} link="live" shell={shell} />));
const storedPanels = () => panesOf(loadWorkspace().ws.layout.root).map((p) => p.panel).sort();

describe('a stored agents-overview pane under the window shell', () => {
  it('is not drawn, and stays in the saved workspace for the old frame', async () => {
    saveWorkspace({ ws: { ...workspaceOf({ version: LAYOUT_VERSION, root: { type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [
      { type: 'pane', id: 'p1', panel: 'fleet' }, { type: 'pane', id: 'p2', panel: 'agent', bind: { agent: 'n1/a' } },
    ] } }), focus: 'p1' }, touched: true });
    draw(true);
    await act(async () => { await vi.advanceTimersByTimeAsync(500); });
    expect(document.querySelector('main[data-place="agents"]')).not.toBeNull();
    expect(document.querySelector('.fleet-summary')).toBeNull();
    expect(storedPanels()).toEqual(['agent', 'fleet']);
    // Off again (`agora.shell=off`): the old frame draws the pane it kept.
    act(() => root.unmount());
    root = createRoot(host);
    forgetLoaded();
    draw(false);
    await act(async () => { await vi.advanceTimersByTimeAsync(500); });
    expect(document.querySelector('.fleet-summary')).not.toBeNull();
    expect(storedPanels()).toEqual(['agent', 'fleet']);
  });
});
