// @vitest-environment jsdom
// t-2346: each agent's number after its name, in the left list (its groups and Needs you), the Fleet console's tiles and request
// cards, and a pane's bar; "mac #40" where two agents shown together share a number; the full id in the tooltip and the accessible
// name; the list's search finds "#113", "113" and "agent-113".
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ApprovalModel, MachineModel } from '../net/view';
import { resetGroupBy, saveGroupBy } from '../net/fleetPrefs';
import { resetProjectList } from '../net/projectList';
import type { AnswerGuard } from './useAnswerGuard';
import type { TerminalSource } from '../terminal/source';
import { BUILTIN_REGISTRY, type HostActions } from '../layout/builtinPanels';
import { workspaceOf, type Action } from '../layout/engine';
import type { PanelState } from '../layout/panels';
import { LAYOUT_VERSION } from '../layout/tree';
import { Workspace } from '../layout/Workspace';
import { Explorer } from './Explorer';
import { FleetConsole } from './FleetConsole';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); resetProjectList(); resetGroupBy(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); document.body.replaceChildren(); localStorage.clear(); resetProjectList(); resetGroupBy(); });

const agent = (node: string, local: string, name: string, extra: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: `${node}/${local}`, name, kind: 'claude', accent: 'var(--agent-teal)', state: 'working', machine: node, machineId: node, workspace: '/w/app', project: 'app', projectId: 'id:app', preview: '', ...extra });
const fleet = [
  agent('blackview', 'agent-113', 'claude · amber', { state: 'needs-you' }),
  agent('blackview', 'agent-40', 'codex · teal'),
  agent('mac', 'agent-40', 'claude · sky'),
  agent('laptop', 'a1', 'shell · rose'),
];
const machines = ['blackview', 'mac', 'laptop'].map((id) => ({ id, name: id, os: 'linux', online: true, agentsRunning: 1, lastSeenMs: Date.now() })) as MachineModel[];
const noop = () => {};
const numbers = (el: ParentNode = host) => [...el.querySelectorAll('[data-agent-number]')].map((n) => [n.getAttribute('data-agent-number'), n.querySelector('[aria-hidden]')?.textContent]);

describe('the left list', () => {
  const list = () => act(() => root.render(<Explorer by="project" onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={[]} projects={[]} project=""
    onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));

  it('puts the number after the name, the machine too on a clash, the full id in the tooltip and the accessible name', () => {
    list();
    const waiting = host.querySelector('[data-needs-you]');
    expect(numbers(waiting ?? undefined)).toEqual([['blackview/agent-113', '#113']]);
    const cards = [...host.querySelectorAll('[data-group] [data-agent-row]')];
    expect(cards.map((c) => [c.querySelector('[data-agent-name]')?.textContent, c.querySelector('[data-agent-number] [aria-hidden]')?.textContent ?? null])).toEqual(expect.arrayContaining([
      ['claude · amber', '#113'], ['codex · teal', 'blackview #40'], ['claude · sky', 'mac #40'], ['shell · rose', null],
    ]));
    const mark = host.querySelector('[data-agent-number="mac/agent-40"]');
    expect(mark?.getAttribute('title')).toBe('mac/agent-40');
    expect(mark?.querySelector('.sr-only')?.textContent).toBe('Agent mac/agent-40');
    // The number comes right after the name. On a clash its machine gives way before the name does, "#40" stays whole (t-15613);
    // a number alone never shrinks.
    const cell = mark?.closest('[data-agent-name-cell]');
    expect(cell?.firstElementChild?.hasAttribute('data-agent-name')).toBe(true);
    expect(cell?.firstElementChild?.className).toContain('shrink');
    expect(mark?.className).toContain('shrink-[999]');
    expect(mark?.querySelector('[aria-hidden] > .flex-none')?.textContent).toBe(' #40');
    expect(host.querySelector('[data-agent-number="blackview/agent-113"]')?.className).toContain('flex-none');
  });

  it('finds an agent by "#113", "113" and "agent-113" in every grouping', () => {
    for (const by of ['project', 'machine', 'kind'] as const) {
      saveGroupBy(by, { setItem: () => {} });
      act(() => root.render(<Explorer by={by} onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={[]} projects={[]} project=""
        onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
      const search = host.querySelector<HTMLInputElement>('input[type=search]');
      for (const q of ['#40', '40', 'agent-40']) {
        act(() => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(search, q); search?.dispatchEvent(new Event('input', { bubbles: true })); });
        const shown = [...host.querySelectorAll('[data-agent-row]')].map((r) => r.getAttribute('data-agent-row')).sort();
        expect(shown, `${by} ${q}`).toEqual(['blackview/agent-40', 'mac/agent-40']);
      }
      act(() => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(search, ''); search?.dispatchEvent(new Event('input', { bubbles: true })); });
    }
  });
});

describe('the Fleet console', () => {
  it('shows the number on each tile and request card, by the same rule', () => {
    saveGroupBy('machine', { setItem: () => {} });
    const approval = { id: 'blackview/9', node: 'blackview', localId: '9', agentId: 'blackview/agent-113', agentName: 'claude · amber', machineName: 'blackview', action: 'fs.write', detail: '{"path":"src/a.rs"}', expiresMs: Date.now() + 60_000 } as unknown as ApprovalModel;
    act(() => root.render(<FleetConsole fleet={fleet} machines={machines} approvals={[approval]} link="live" now={Date.now()} onOpen={noop} />));
    const tiles = [...host.querySelectorAll('.tile')].map((tile) => [tile.querySelector('.tile__name')?.firstChild?.textContent, tile.querySelector('[data-agent-number] [aria-hidden]')?.textContent ?? null]);
    expect(tiles).toEqual(expect.arrayContaining([['codex · teal', 'blackview #40'], ['claude · sky', 'mac #40'], ['shell · rose', null]]));
    const asks = [...host.querySelectorAll('.fleet-ask')].map((c) => c.querySelector('[data-agent-number]')?.getAttribute('data-agent-number'));
    expect(asks).toContain('blackview/agent-113');
  });
});

describe('a pane', () => {
  it('names its agent\'s number in its bar', () => {
    const state: PanelState = Object.freeze({ fleet, machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' as const });
    const actions = Object.freeze({ openAgent: noop, openFromHome: noop, openTool: noop, review: noop, history: noop, browse: noop, showNeeds: noop, showChanges: noop, dismiss: noop, answers: {} as AnswerGuard, chat: {} }) as HostActions;
    const terminalFor = (): TerminalSource => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) });
    const ws = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [
      { type: 'pane', id: 'p1', panel: 'agent', bind: { agent: 'mac/agent-40' } }, { type: 'pane', id: 'p2', panel: 'agent', bind: { agent: 'laptop/a1' } },
    ] } });
    act(() => root.render(<div style={{ position: 'relative', width: 800, height: 600 }}>
      <Workspace ws={ws} dispatch={(_a: Action) => {}} fleet={fleet} bindings={{ attention: new Map() }} narrow={false} panels={BUILTIN_REGISTRY} state={state} sources={{}}
        actions={actions} terminalFor={terminalFor} welcome={<p />} />
    </div>));
    expect([...host.querySelectorAll('[data-pane-label]')].map((bar) => bar.querySelector('[data-agent-number] [aria-hidden]')?.textContent ?? null)).toEqual(['mac #40', null]);
  });
});
