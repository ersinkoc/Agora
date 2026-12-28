// @vitest-environment jsdom
// t-16326: Review on a board's card opens the agent where its question can be answered (its conversation or its terminal), whatever view
// its pane was left on; the plain button beside another holder keeps the pane's view.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { BoardModel } from '../net/view';
import { workspaceOf } from '../layout/engine';
import { forgetLoaded, loadWorkspace, saveWorkspace } from '../layout/store';
import { LAYOUT_VERSION, panesOf, type Pane } from '../layout/tree';
import { preloadBoard } from './DeferredBoard';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';

vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));
beforeAll(() => preloadBoard());

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  setLanguage('en');
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); forgetLoaded(); localStorage.clear(); window.location.hash = ''; vi.unstubAllGlobals(); });

const draw = (state: AgentTileModel['state'], bind: Pane['bind']) => {
  localStorage.setItem('agora.shell.place', 'board');
  saveWorkspace({ ws: { ...workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel: 'agent-tasks', bind } }), focus: 'p1' }, touched: true });
  const agent: AgentTileModel = { id: 'n1/a', name: 'claude · amber', accent: '', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state, preview: '', terminal: true, projectId: 'p' };
  const board: BoardModel = { projectId: 'p', project: 'shop', shared: true, folders: [], leases: [], tasks: [{ id: 'p/t-1', taskId: 't-1', title: 'Port the parser', status: 'claimed',
    owner: agent.name, ownerId: agent.id, ownerState: state, context: { agentId: agent.id, path: '/w', branch: 'main', online: true, conversation: true } }] };
  act(() => root.render(<Console agents={[agent]} machines={[]} approvals={[]} messages={[]} boards={[board]} terminalFor={() => demoSource('x')} onOpen={() => {}} link="live" />));
};
const press = async (selector: string) => {
  act(() => host.querySelector<HTMLElement>('[data-project-view="columns"]')?.click());
  const button = host.querySelector<HTMLButtonElement>(`[data-task-id] ${selector}`);
  expect(button).not.toBeNull();
  await act(async () => { button?.click(); await new Promise((done) => setTimeout(done, 400)); });
  expect(document.querySelector('main[data-place="agents"]')).not.toBeNull();
  return panesOf(loadWorkspace().ws.layout.root).map((p) => p.panel);
};

for (const bind of [{ agent: 'n1/a' }, { follow: 'selection' }] as const) {
  it(`Review shows the agent itself in a pane left on Tasks (${JSON.stringify(bind)})`, async () => {
    draw('needs-you', bind);
    expect(await press('[data-board-answer]')).toEqual(['agent']);
  });
}
it('the button of a holder that asks nothing keeps the view', async () => {
  draw('working', { agent: 'n1/a' });
  expect(await press('[data-board-holder] button')).toEqual(['agent-tasks']);
});
