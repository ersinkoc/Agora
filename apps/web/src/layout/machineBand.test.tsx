// @vitest-environment jsdom
// ADR-0113 amendment: with two machines or more, an agent's pane head carries its machine's frame colour before the machine's name (t-15766), the one the window assigns to
// that machine; with one machine there is no mark. A colour chosen on this device wins.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { AnswerGuard } from '../components/useAnswerGuard';
import type { MachineModel } from '../net/view';
import { assignMachineColours, chooseMachineColour, defaultMachineColour } from '../net/machineColour';
import { BUILTIN_REGISTRY, type HostActions } from './builtinPanels';
import { workspaceOf } from './engine';
import type { PanelState } from './panels';
import { LAYOUT_VERSION } from './tree';
import { Workspace } from './Workspace';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

const agent: AgentTileModel = { id: 'laptop/a1', name: 'claude · teal', accent: 'var(--agent-teal)', machine: 'laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', state: 'working', preview: '' };
const machine = (id: string): MachineModel => ({ id, name: id, os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 });
const none = () => {};
const actions: HostActions = Object.freeze({ openAgent: none, openFromHome: none, openTool: none, review: none, history: none, browse: none, showNeeds: none, showChanges: none, dismiss: none, answers: {} as AnswerGuard, chat: {} });

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); window.localStorage.clear(); });

const draw = (machines: MachineModel[]) => {
  const state: PanelState = Object.freeze({ fleet: [agent], machines, approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' as const });
  const ws = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel: 'agent', bind: { agent: agent.id } } });
  act(() => root.render(<div style={{ position: 'relative', width: 800, height: 600 }}>
    <Workspace ws={ws} dispatch={none} fleet={[agent]} bindings={{ attention: new Map() }} narrow={false} panels={BUILTIN_REGISTRY} state={state} sources={{}} actions={actions}
      terminalFor={() => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) })} welcome={<p />} />
  </div>));
  return host.querySelector<HTMLElement>('.pane-head__machine .pane-head__machine-mark');
};

describe('the machine mark on a pane head', () => {
  it('is drawn with the machine\'s assigned colour when the window knows two machines or more', () => {
    const band = draw([machine('laptop'), machine('desk')]);
    expect(band?.dataset.machineColour).toBe(assignMachineColours(['laptop', 'desk'], { v: 1, machines: {} }).get('laptop'));
    expect(band?.style.background).toContain('var(--agent-');
    expect(band?.title).toContain('laptop');
  });

  it('is not drawn with one machine', () => {
    expect(draw([machine('laptop')])).toBeNull();
  });

  it('follows a colour chosen on this device', () => {
    const other = defaultMachineColour('laptop') === 'violet' ? 'sky' : 'violet';
    act(() => chooseMachineColour('laptop', other));
    expect(draw([machine('laptop'), machine('desk')])?.dataset.machineColour).toBe(other);
  });
});
