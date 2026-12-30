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
import { leaderFirst, runHex, teamKey, type TeamV } from '../net/team';
import { AgentTile } from './AgentTile';
import { AgentAvatar, RoleBadge } from './kit';
import { setTeamChatPostAccess } from '../net/teamChatPost';
import { Explorer } from './Explorer';
import { FleetMap } from './FleetMap';
import { TeamContext, type TeamSource } from './teamSource';
import { TeamChat } from './TeamChat';
import { TeamChatComposer } from './TeamChatComposer';
import type { AnswerGuard } from './useAnswerGuard';
import { BUILTIN_REGISTRY, type HostActions } from '../layout/builtinPanels';
import { workspaceOf } from '../layout/engine';
import type { PanelState } from '../layout/panels';
import { LAYOUT_VERSION } from '../layout/tree';
import { Workspace } from '../layout/Workspace';
import type { MachineModel } from '../net/view';
import { PhoneAgent, PhoneHome } from '../phone/Phone';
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
// The leader runs its bound run; the reviewer was restarted (another run, t-9208: "Restarted", not "Not running"); the third agent has no role.
const fleet = [tile('a1', 'claude · amber', 1, 11), tile('a2', 'codex · teal', 2, 99), tile('a3', 'gemini · sky', 3, 13)];
const team: TeamV = { projectId: 'p', writer: '', version: '3', members: [
  { identity: { node: 'm1', agent: 'a1', firstRun: runHex(run(1))! }, role: 'leader', boundRun: runHex(run(11)) },
  { identity: { node: 'm1', agent: 'a2', firstRun: runHex(run(2))! }, role: 'reviewer', boundRun: runHex(run(12)) },
] };
const source: TeamSource = { teams: new Map([[teamKey('p', ''), team]]), agents: fleet, online: new Set(['m1']), speaks: () => true };
const draw = (node: React.ReactNode) => act(() => root.render(<TeamContext.Provider value={source}>{node}</TeamContext.Provider>));
const said = (b: Element | null | undefined) => b && `${b.getAttribute('data-team-role-badge')}${b.hasAttribute('data-team-role-away') ? ` ${b.getAttribute('data-team-role-away')}` : ''}`;
const EXPECTED = ['leader', 'reviewer restarted', null];

describe('t-5806 a role badge wherever an agent is named', () => {
  it('the sidebar row, in a word that is an icon where the row is narrow', () => {
    draw(<Explorer by="machine" onBy={() => {}} spread={new Map()} fleet={fleet} machines={[]} open={[]} projects={[]} project="" onProject={() => {}} onToggle={() => {}} onCollapse={() => {}} onDismiss={() => {}} />);
    const badge = (id: string) => host.querySelector(`[data-agent-row="m1/${id}"] [data-team-role-badge]`);
    expect(['a1', 'a2', 'a3'].map((id) => said(badge(id)))).toEqual(EXPECTED);
    expect(badge('a1')?.className).toContain('role-badge--row');
    expect(badge('a1')?.className).not.toContain('role-badge--compact');
    // The word shows unless the row (its @container) is under 15rem; then the icon does, and the word stays for a screen reader.
    const [icon, word] = [...(badge('a1')?.children ?? [])];
    expect([word?.textContent, word?.className]).toEqual(['Leader', '@max-[15rem]:sr-only']);
    expect([icon?.tagName, icon?.getAttribute('aria-hidden')]).toEqual(['svg', 'true']);
    expect(badge('a2')?.getAttribute('title')).toBe('Reviewer: Restarted');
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
    expect(agents.map((g) => g.querySelector('title')?.textContent)).toEqual(['claude · amber · Leader · Working', 'codex · teal · Reviewer: Restarted · Working', 'gemini · sky · Working']);
    expect(agents.map((g) => said(g.querySelector('[data-team-role-badge]')))).toEqual(EXPECTED);
    expect(agents[0]?.getAttribute('aria-label')).toContain('Leader');
  });

  it('the Team chat "To" picker, as each agent\'s quiet hint', () => {
    setTeamChatPostAccess({ post: vi.fn() });
    draw(<TeamChatComposer fleet={fleet} />);
    act(() => { host.querySelector<HTMLButtonElement>('.team-composer__to button[aria-haspopup="menu"]')!.click(); });
    const items = [...document.querySelectorAll('[role="menu"] [role="menuitemradio"]')].map((b) => b.textContent);
    expect(items).toEqual(['Everyone in agora', 'claude · amberLeader', 'codex · tealReviewer: Restarted', 'gemini · sky']);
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

  it('the phone\'s Home rows, as an icon after the name (its Agents tab is the sidebar list)', () => {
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

  it('t-11062: a Home card shows its role as the first tag of its foot, and the leader\'s avatar wears the crown', () => {
    draw(<>{fleet.map((a) => <AgentTile key={a.id} agent={a} context={{ group: 'project', now: 1, short: true }} />)}</>);
    const tiles = [...host.querySelectorAll('.tile')];
    expect(tiles.map((t) => said(t.querySelector('.tile__foot > [data-team-role-badge]:first-child')))).toEqual(EXPECTED);
    expect(tiles.map((t) => !!t.querySelector('.tile__head [data-leader-crown]'))).toEqual([true, false, false]);
  });

  it('t-11062: the crown only on the middle and large avatars, and a standing-alone avatar says Leader at every size', () => {
    draw(<>{(['s', 'm', 'l'] as const).map((size) => <AgentAvatar key={size} role={{ role: 'leader' }} accent="var(--agent-teal)" kind="claude" size={size} label="claude · amber" />)}
      <AgentAvatar role={{ role: 'reviewer' }} accent="var(--agent-teal)" kind="claude" label="codex · teal" /></>);
    const avatars = [...host.querySelectorAll('.kit-avatar')];
    expect(avatars.map((a) => !!a.querySelector('[data-leader-crown]'))).toEqual([false, true, true, false]);
    expect(avatars.map((a) => a.getAttribute('aria-label'))).toEqual(['claude · amber, Leader', 'claude · amber, Leader', 'claude · amber, Leader', 'codex · teal']);
    expect(avatars[1]?.querySelector('[data-leader-crown]')?.getAttribute('class')).toBe('kit-avatar__lead');
  });

  it('t-11062: the leader\'s chip keeps its word at every width but the narrowest rows; the others\' collapse to their icon on a narrow screen', () => {
    draw(<><RoleBadge role="leader" /><RoleBadge role="reviewer" /><RoleBadge role="communications" /></>);
    const words = [...host.querySelectorAll('[data-team-role-badge]')].map((b) => b.querySelector('span')?.className);
    expect(words).toEqual(['', 'max-md:sr-only', 'max-md:sr-only']);
    const leader = host.querySelector('[data-team-role-badge="leader"]');
    expect(leader?.className).toContain('role-badge--leader');
    expect(leader?.textContent).toBe('Leader');
  });

  it('t-11062: the leader first in the sidebar\'s groups and in leaderFirst; one that is away keeps its place', () => {
    const shuffled = [fleet[2]!, fleet[1]!, fleet[0]!];
    draw(<Explorer by="machine" onBy={() => {}} spread={new Map()} fleet={shuffled} machines={[]} open={[]} projects={[]} project="" onProject={() => {}} onToggle={() => {}} onCollapse={() => {}} onDismiss={() => {}} />);
    expect([...host.querySelectorAll('[data-agent-row]')].map((r) => r.getAttribute('data-agent-row'))).toEqual(['m1/a1', 'm1/a3', 'm1/a2']);
    const roles = new Map([['x', { role: 'developer' as const }], ['y', { role: 'leader' as const }]]);
    expect(leaderFirst([{ id: 'x' }, { id: 'z' }, { id: 'y' }], roles).map((a) => a.id)).toEqual(['y', 'x', 'z']);
    expect(leaderFirst([{ id: 'x' }, { id: 'y' }], new Map([['y', { role: 'leader' as const, away: 'offline' as const }]])).map((a) => a.id)).toEqual(['x', 'y']);
    expect(leaderFirst([{ id: 'x' }], new Map()).map((a) => a.id)).toEqual(['x']);
  });

  it('t-11062: the phone\'s agent screen, under the name beside the state', () => {
    const head = (a: AgentTileModel) => {
      draw(<PhoneAgent agent={a} agents={fleet} approvals={[]} machines={[]} boards={[]} onBack={() => {}} onOpen={() => {}} />);
      return said(host.querySelector('.agent-phone-status [data-team-role-badge]'));
    };
    expect(fleet.map(head)).toEqual(EXPECTED);
  });

  it('t-16363: the phone\'s subtitle says itself when the warning, the role and the activity stand together', () => {
    const crowded = (over: Partial<AgentTileModel>, tokens: number) => {
      const session = { modes: [], models: [], currentMode: '', currentModel: '', contextTokens: tokens, contextWindow: 100_000 };
      draw(<PhoneAgent agent={{ ...fleet[0]!, terminal: false, state: 'working', session, ...over }} agents={fleet} approvals={[]} machines={[]} boards={[]} onBack={() => {}} onOpen={() => {}} />);
      const sub = host.querySelector('.phone-subtitle')!;
      const all = !!sub.querySelector('[data-context-high]') && !!sub.querySelector('[data-team-role-badge]') && !!sub.querySelector('.phone-activity');
      expect(sub.hasAttribute('data-crowded')).toBe(all);
      return all;
    };
    expect(crowded({}, 90_000)).toBe(true);
    // Over its terminal the row is one line of a fixed height (t-16340): nothing takes a second one.
    draw(<PhoneAgent agent={{ ...fleet[0]!, state: 'working', session: { modes: [], models: [], currentMode: '', currentModel: '', contextTokens: 90_000, contextWindow: 100_000 } }}
      agents={fleet} approvals={[]} machines={[]} boards={[]} onBack={() => {}} onOpen={() => {}} />);
    expect(host.querySelector('.phone-subtitle [data-context-high]')).not.toBeNull();
    expect(host.querySelector('.phone-subtitle')!.hasAttribute('data-crowded')).toBe(false);
    expect(crowded({}, 10_000)).toBe(false);
    expect(crowded({ id: 'm1/none' }, 90_000)).toBe(false);
    expect(crowded({ state: 'idle' }, 90_000)).toBe(false);
  });

  it('t-11062: a helper another agent started wears the corner mark before "started by" on its tile', () => {
    const helper = { ...fleet[2]!, id: 'm1/h1', parentId: 'm1/a1', parentName: 'claude · amber' };
    draw(<AgentTile agent={helper} />);
    const mark = host.querySelector('[data-helper-mark]');
    expect(mark?.textContent).toBe('started by claude · amber');
    expect(mark?.firstElementChild?.tagName).toBe('svg');
  });
});
