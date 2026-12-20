// @vitest-environment jsdom
// t-11999 (the t-11453 follow-up): a tool pane asked for from outside the window (the palette's Terminal, Changes, Files, File manager,
// or a terminal just started from Machines) opens in the panes, and the panes are the Agents place, so the window goes there as it does
// for a panel; already there, it stays where it is (its agent, no new step on Back). One that waits for its agent goes once it opens.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetLoaded, loadWorkspace } from '../layout/store';
import { panesOf } from '../layout/tree';
import { requestTool } from '../layout/requests';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent = (id: string): AgentTileModel =>
  ({ id, name: `claude · ${id}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'working', preview: '', terminal: true });

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  localStorage.clear();
  window.location.hash = '';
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

const draw = (ids: string[]) => act(() => root.render(<Console agents={ids.map(agent)} machines={[]} approvals={[]} messages={[]}
  terminalFor={() => demoSource('x')} onOpen={() => {}} link="live" />));
const settle = () => act(async () => { await vi.advanceTimersByTimeAsync(300); });
const place = () => document.querySelector('main[data-place]')?.getAttribute('data-place');
const panels = () => panesOf(loadWorkspace().ws.layout.root).map((p) => p.panel);

describe('a tool asked for from outside the window', () => {
  for (const from of ['settings', 'machines']) {
    it(`opens in the Agents place, asked for from ${from}`, async () => {
      localStorage.setItem('agora.shell.place', from);
      draw(['n1/a']);
      await settle();
      expect(place()).toBe(from);
      act(() => requestTool({ panel: 'changes', agent: 'n1/a' }));
      await settle();
      expect(place()).toBe('agents');
      expect(panels()).toContain('changes');
    });
  }

  it('keeps the Agents place and its agent when the window is already there', async () => {
    localStorage.setItem('agora.shell.place', 'agents');
    localStorage.setItem('agora.shell.item', 'n1/a');
    draw(['n1/a']);
    await settle();
    const before = window.location.hash;
    act(() => requestTool({ panel: 'files', agent: 'n1/a' }));
    await settle();
    expect(place()).toBe('agents');
    expect(localStorage.getItem('agora.shell.item')).toBe('n1/a');
    expect(window.location.hash).toBe(before);
    expect(panels()).toContain('files');
  });

  it('a terminal started from Machines goes to Agents once its agent is there, not before', async () => {
    localStorage.setItem('agora.shell.place', 'machines');
    draw(['n1/a']);
    await settle();
    act(() => requestTool({ panel: 'terminal', agent: 'n1/t', wait: true }));
    await settle();
    expect(place()).toBe('machines');
    draw(['n1/a', 'n1/t']);
    await settle();
    expect(place()).toBe('agents');
  });
});
