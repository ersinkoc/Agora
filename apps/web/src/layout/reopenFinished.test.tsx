// @vitest-environment jsdom
import { savePlace } from '../shell/nav';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { Console } from '../components/Console';
import { setLanguage, t } from '../i18n';
import { runCommand } from '../keys/registry';
import { forgetClosed } from './closed';
import { closeContextMenu, ContextMenuHost } from './ContextMenu';
import { workspaceOf } from './engine';
import { forgetLoaded, saveWorkspace } from './store';
import { LAYOUT_VERSION } from './tree';
import type { AgentTileModel } from '../model';
import { demoSource } from '../terminal/source';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const agent = (id: string, closed = false): AgentTileModel => ({ id, name: id, accent: 'var(--agent-teal)',
  machine: 'Laptop', workspace: 'proj', state: closed ? 'finished' : 'idle', preview: '', terminal: false, closed });
const pane = (id: string) => ({ type: 'pane' as const, id, panel: 'agent', bind: { agent: id } });

it.each([
  { input: 'command', state: 'finished', shown: true },
  { input: 'menu', state: 'finished', shown: true },
  { input: 'command', state: 'running', shown: true },
  { input: 'menu', state: 'gone', shown: false },
])('Reopen closed tab by $input when the agent is $state', async ({ input, state, shown }) => {
  vi.useFakeTimers();
  setLanguage('en');
  localStorage.clear();
  savePlace('agents');
  forgetLoaded();
  forgetClosed();
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  const active = agent('alpha');
  const other = agent('bravo');
  const draw = (agents: AgentTileModel[]) => act(() => root.render(<><Console agents={agents} machines={[]} approvals={[]} messages={[]}
    terminalFor={() => demoSource('')} onOpen={() => {}} link="live" /><ContextMenuHost /></>));
  const shownPane = () => host.querySelector('[data-pane][data-agent="alpha"]');
  try {
    saveWorkspace({ ws: workspaceOf({ version: LAYOUT_VERSION, root: { type: 'split', direction: 'row', ratios: [0.5, 0.5],
      children: [pane('alpha'), pane('bravo')] } }), touched: true });
    draw([active, other]);
    expect(shownPane()).not.toBeNull();
    act(() => { expect(runCommand('layout.close-pane')).toBe(true); });
    expect(shownPane()).toBeNull();
    draw(state === 'gone' ? [other] : [agent('alpha', state === 'finished'), other]);
    if (input === 'command') act(() => { expect(runCommand('layout.reopen')).toBe(true); });
    else {
      const bar = host.querySelector('[data-pane-label]');
      expect(bar).not.toBeNull();
      act(() => { bar?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2 })); });
      const reopen = [...document.querySelectorAll<HTMLButtonElement>('[role=menuitem]')].find((item) => item.textContent?.includes(t('layout-reopen')));
      expect(reopen?.disabled).toBe(false);
      act(() => reopen?.click());
    }
    expect(!!shownPane()).toBe(shown);
  } finally {
    act(() => { closeContextMenu(); root.unmount(); });
    await vi.runOnlyPendingTimersAsync();
    vi.useRealTimers();
    host.remove();
    forgetClosed();
    forgetLoaded();
    localStorage.clear();
  }
});
