// @vitest-environment jsdom
// t-5806: every place that names an agent shows its team role from the window's teams (`useAgentRoles`): the sidebar row, the pane's head,
// Team chat's author line, the map's agent, the map's agent list, the phone's Home rows, the Machines page, and the pickers (Team chat's
// "To", the hand-on target). The board's card and its details are pinned in boardChores.test.tsx and here. An agent with no role shows
// nothing; a role whose run is not the bound one is the dimmed chip that says so.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { runHex, teamKey, type TeamV } from '../net/team';
import { setTeamChatPostAccess } from '../net/teamChatPost';
import { Explorer } from './Explorer';
import { FleetMap } from './FleetMap';
import { TeamContext, type TeamSource } from './ProjectTeam';
import { TeamChat } from './TeamChat';
import { TeamChatComposer } from './TeamChatComposer';
import type { AnswerGuard } from './useAnswerGuard';
import { BUILTIN_REGISTRY, type HostActions } from '../layout/builtinPanels';
import { workspaceOf } from '../layout/engine';
import type { PanelState } from '../layout/panels';
import { LAYOUT_VERSION } from '../layout/tree';
import { Workspace } from '../layout/Workspace';
import type { MachineModel } from '../net/view';
import { PhoneHome } from '../phone/Phone';
import { machinesPlace } from '../shell/MachinesPlace';
import type { PlaceProps } from '../shell/place';

vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); document.body.replaceChildren(); setTeamChatPostAccess(undefined); });

const run = (byte: number) => new Uint8Array(16).fill(byte);
const tile = (id: string, name: string, first: number, live: number): AgentTileModel => ({ id: `m1/${id}`, name, kind: 'claude', accent: 'var(--agent-teal)',
  machine: 'm1', machineId: 'm1', workspace: '/w', project: 'agora', projectId: 'p', state: 'working', preview: '', firstRunId: runHex(run(first)), runId: run(live) });
// The leader runs its bound run; the reviewer was restarted (another run); the third agent has no role.
const fleet = [tile('a1', 'claude · amber', 1, 11), tile('a2', 'codex · teal', 2, 99), tile('a3', 'gemini · sky', 3, 13)];
const team: TeamV = { projectId: 'p', writer: '', version: '3', members: [
  { identity: { node: 'm1', agent: 'a1', firstRun: runHex(run(1))! }, role: 'leader', boundRun: runHex(run(11)) },
  { identity: { node: 'm1', agent: 'a2', firstRun: runHex(run(2))! }, role: 'reviewer', boundRun: runHex(run(12)) },
] };
const source: TeamSource = { teams: new Map([[teamKey('p', ''), team]]), agents: fleet, online: new Set(['m1']), speaks: () => true };
const draw = (node: React.ReactNode) => act(() => root.render(<TeamContext.Provider value={source}>{node}</TeamContext.Provider>));
const said = (b: Element | null | undefined) => b && `${b.getAttribute('data-team-role-badge')}${b.hasAttribute('data-team-role-away') ? ` ${b.getAttribute('data-team-role-away')}` : ''}`;
const EXPECTED = ['leader', 'reviewer not-running', null];

describe('t-5806 a role badge wherever an agent is named', () => {
  it('the sidebar row, in a word that is one letter where the row is narrow', () => {
    draw(<Explorer by="machine" onBy={() => {}} spread={new Map()} fleet={fleet} machines={[]} open={[]} projects={[]} project="" onProject={() => {}} onToggle={() => {}} onCollapse={() => {}} onDismiss={() => {}} />);
    const badge = (id: string) => host.querySelector(`[data-agent-row="m1/${id}"] [data-team-role-badge]`);
    expect(['a1', 'a2', 'a3'].map((id) => said(badge(id)))).toEqual(EXPECTED);
    expect(badge('a1')?.className).toContain('role-badge--row');
    expect(badge('a1')?.className).not.toContain('role-badge--compact');
    // The word shows unless the row (its @container) is under 15rem; then the letter does, and the word stays for a screen reader.
    const [word, letter] = [...(badge('a1')?.children ?? [])];
    expect([word?.textContent, word?.className]).toEqual(['Leader', '@max-[15rem]:sr-only']);
    expect([letter?.textContent, letter?.className, letter?.getAttribute('aria-hidden')]).toEqual(['L', 'hidden @max-[15rem]:inline', 'true']);
    expect(badge('a2')?.getAttribute('title')).toBe('Reviewer: Not running');
  });

  it('Team chat\'s author line', () => {
    const msg = (fromId: string, from: string) => ({ from, fromId, to: 'everyone', body: `from ${from}`, atMs: 1, crossMachine: false });
    draw(<TeamChat messages={fleet.map((a) => msg(a.id, a.name))} fleet={fleet} now={2} />);
    const rows = [...host.querySelectorAll('button.team-msg')];
    expect(rows.map((r) => said(r.querySelector('.team-msg__line [data-team-role-badge]')))).toEqual(EXPECTED);
  });

  it('the map\'s agent, in its name and tooltip too', () => {
    draw(<FleetMap machines={[{ id: 'm1', name: 'm1', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: 1 }]} fleet={fleet} messages={[]} onOpen={() => {}} />);
    const agents = [...host.querySelectorAll('.fleet-map__agent')];
    expect(agents.map((g) => g.querySelector('title')?.textContent)).toEqual(['claude · amber · Leader · Working', 'codex · teal · Reviewer: Not running · Working', 'gemini · sky · Working']);
    expect(agents.map((g) => said(g.querySelector('[data-team-role-badge]')))).toEqual(EXPECTED);
    expect(agents[0]?.getAttribute('aria-label')).toContain('Leader');
  });

  it('the Team chat "To" picker, as each agent\'s quiet hint', () => {
    setTeamChatPostAccess({ post: vi.fn() });
    draw(<TeamChatComposer fleet={fleet} />);
    act(() => { host.querySelector<HTMLButtonElement>('.team-composer__to button[aria-haspopup="menu"]')!.click(); });
    const items = [...document.querySelectorAll('[role="menu"] [role="menuitemradio"]')].map((b) => b.textContent);
    expect(items).toEqual(['Everyone in agora', 'claude · amberLeader', 'codex · tealReviewer: Not running', 'gemini · sky']);
  });

  it('the pane\'s head', () => {
    const noop = () => {};
    const state: PanelState = { fleet, machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 1, link: 'live' };
    const actions = { openAgent: noop, openFromHome: noop, openTool: noop, review: noop, history: noop, browse: noop, showNeeds: noop, showChanges: noop, dismiss: noop,
      answers: {} as AnswerGuard, chat: {}, closeAgent: async () => undefined } as unknown as HostActions;
    const head = (agent: AgentTileModel) => {
      const ws = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel: 'agent', bind: { agent: agent.id } } });
      draw(<div style={{ position: 'relative', width: 1000, height: 700 }}><Workspace ws={ws} dispatch={noop} fleet={fleet} bindings={{ attention: new Map() }} narrow={false}
        panels={BUILTIN_REGISTRY} state={state} sources={{}} actions={actions} terminalFor={() => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) })} welcome={<p />} /></div>);
      return said(host.querySelector('[data-pane-head] .pane-head__name [data-team-role-badge]'));
    };
    expect(fleet.map(head)).toEqual(EXPECTED);
  });

  it('the phone\'s Home rows, as one letter after the name (its Agents tab is the sidebar list)', () => {
    const m1: MachineModel = { id: 'm1', name: 'm1', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: 0 };
    draw(<PhoneHome view="home" agents={fleet} machines={[m1]} approvals={[]} link="live" onOpen={() => undefined} boards={[]} />);
    const badge = (a: AgentTileModel) => [...host.querySelectorAll('.phone-row')].find((row) => row.textContent?.includes(a.name))?.querySelector('[data-team-role-badge]');
    expect(fleet.map((a) => said(badge(a)))).toEqual(EXPECTED);
    expect(badge(fleet[0]!)?.className).toContain('role-badge--compact');
  });

  it('the Machines page\'s agents of each machine', () => {
    const Main = machinesPlace.Main;
    const state = { machines: [{ id: 'm1', name: 'm1', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: 0 }], fleet, now: 0 };
    draw(<Main {...({ state, actions: { openAgent: () => {} }, nav: {} } as unknown as PlaceProps)} />);
    const badge = (a: AgentTileModel) => [...host.querySelectorAll('.shell-machine__agent')].find((row) => row.textContent?.includes(a.name))?.querySelector('[data-team-role-badge]');
    expect(fleet.map((a) => said(badge(a)))).toEqual(EXPECTED);
  });
});
