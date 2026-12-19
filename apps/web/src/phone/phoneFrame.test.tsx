// @vitest-environment jsdom
// t-4269 (UI round 3, R3-8; the t-4232 gap audit item 3, notes-199.md): the phone as the frame draws it. The bottom bar is Home, Needs
// you (with its count), Agents, Board and More (a page of its own since t-4421). Home starts with the
// first request once, as a card with its wide Allow, then "N more in Needs you" and the agents, with a low disk as one quiet line under
// them; no stat tiles and no second copy of the request in a bar at the bottom. Needs you lists every request as a card; Agents lists
// the machines and their agents. The bar at the bottom for a request stays on an agent's own screen.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ApprovalModel, MachineModel } from '../net/view';
import { DOCK_DWELL_MS, PhoneDetails, PhoneHome } from './Phone';
import { demoBoards } from '../fixtures';
import { TeamContext } from '../components/ProjectTeam';
import { FlowContext } from '../flows/flowSource';
import { fixedFlowSource } from '../flows/flowDemo';
import { phoneScreen } from './nav';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); vi.useFakeTimers(); window.location.hash = ''; host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); window.location.hash = ''; });

const GB = 1024 ** 3;
const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id: `n1/${id}`, name: `claude · ${id}`, accent: '', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'shop', state: 'working', preview: '', ...over });
const ask = (id: string, agentId: string): ApprovalModel =>
  ({ id: `n1/${id}`, node: 'n1', localId: id, agentId, agentName: '', action: 'Edit src/auth.rs', detail: '+12 -3', expiresAtMs: 0 }) as ApprovalModel;
const fleet = [agent('a', { state: 'needs-you' }), agent('b', { state: 'needs-you' }), agent('c', { state: 'needs-you' }), agent('d')];
const asks = [ask('r1', 'n1/a'), ask('r2', 'n1/b'), ask('r3', 'n1/c')];
const lowDisk = { cpuCount: 4, cpuBusy: 0, memTotal: 8 * GB, memAvailable: 4 * GB, workspaces: 0, atMs: 1, disks: [{ mount: '/home', total: 100 * GB, free: 2 * GB, data: true, workspaces: true }] };
const machines = [{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 4, lastSeenMs: 0, machine: lowDisk }] as MachineModel[];
const dwell = () => act(async () => { await vi.advanceTimersByTimeAsync(DOCK_DWELL_MS + 50); });
const draw = (view: 'home' | 'needs' | 'agents', approvals = asks, onResolve = vi.fn(async () => undefined)) => {
  act(() => root.render(<PhoneHome view={view} agents={fleet} machines={machines} approvals={approvals} onResolve={onResolve} link="live" onOpen={() => undefined}
    onCommand={() => undefined} onStart={() => undefined} onLock={() => undefined} />));
  return onResolve;
};
const bar = () => host.querySelector('nav.phone__bottom') as HTMLElement;
const cards = () => [...host.querySelectorAll('[id^="phone-ask-"]')];
const allows = () => [...host.querySelectorAll('button')].filter((b) => b.textContent === 'Allow');

describe('the phone addresses', () => {
  it('has a screen for Needs you and one for Agents', () => {
    expect(phoneScreen('#/needs')).toEqual({ kind: 'needs' });
    expect(phoneScreen('#/agents')).toEqual({ kind: 'agents' });
    expect(phoneScreen('#/agent/n1%2Fa')).toEqual({ kind: 'agent', id: 'n1/a' });
  });
});

// t-4501 (R7-3, the round 6 close audit's gap 3): the Board tab's top bar is the other tabs' bar: its title, Search and the theme
// button, with no Back (Board is a place of the bottom bar).
describe("the phone's top bar on every tab", () => {
  const top = () => host.querySelector('header.phone__top') as HTMLElement;
  const controls = () => [...top().querySelectorAll('button')].map((b) => b.getAttribute('aria-label'));
  it('is the same on Board as on Home, Needs you, Agents and More: the title, Search and the theme', () => {
    const onCommand = vi.fn();
    for (const view of ['needs', 'agents', 'more'] as const) {
      act(() => root.render(<PhoneHome view={view} agents={fleet} machines={machines} approvals={asks} link="live" onOpen={() => undefined} onCommand={onCommand} />));
      expect(controls()).toEqual(['Search', 'Choose theme']);
    }
    act(() => root.render(<PhoneDetails tab="board" agents={fleet} machines={machines} boards={demoBoards} messages={[]} onOpen={() => undefined} onBack={() => undefined}
      onCommand={onCommand} bottom={<a href="#/board">Board</a>} />));
    expect(top().querySelector('h1')?.textContent).toBe('Projects');
    expect(controls()).toEqual(['Search', 'Choose theme']);
    act(() => { (top().querySelector('button[aria-label="Search"]') as HTMLButtonElement).click(); });
    expect(onCommand).toHaveBeenCalledTimes(1);
  });

  it('keeps Back, and no Search, on the screens More opens', () => {
    act(() => root.render(<PhoneDetails tab="usage" agents={fleet} machines={machines} boards={[]} messages={[]} onOpen={() => undefined} onBack={() => undefined} onCommand={() => undefined} />));
    expect(controls()).toEqual(['Back to More']);
  });
});

describe("the phone's bottom bar", () => {
  it('is Home, Needs you with its count, Agents, Board and More, the screen shown marked', () => {
    draw('agents');
    const items = [...bar().children] as HTMLElement[];
    // More is a page of its own (t-4421, phoneMore.test.tsx), the last of the five.
    expect(items.map((el) => el.getAttribute('data-phone-tab'))).toEqual(['home', 'needs', 'agents', 'board', 'more']);
    expect(items.map((el) => el.getAttribute('href'))).toEqual(['#/', '#/needs', '#/agents', '#/board', '#/more']);
    expect(items[1]?.textContent).toContain('3');
    expect(items[1]?.getAttribute('aria-label')).toBe('Needs you · 3');
    expect(items[2]?.getAttribute('aria-current')).toBe('page');
    expect(items[0]?.getAttribute('aria-current')).toBeNull();
    // Search, Start, Machines and Settings are inside More, no longer in the bar.
    expect(bar().textContent).not.toContain('Search');
    expect(bar().textContent).not.toContain('Machines');
  });
});

describe('phone Home', () => {
  it('starts with the first request once, as a card with Allow, then how many more wait in Needs you, then the agents', () => {
    draw('home');
    expect(cards()).toHaveLength(1);
    expect(allows()).toHaveLength(1);
    expect(host.querySelector('.phone-dock')).toBeNull();
    expect(host.querySelector('.fleet-summary')).toBeNull();
    const more = host.querySelector('a[href="#/needs"].phone-more') as HTMLAnchorElement;
    expect(more.textContent).toBe('2 more in Needs you');
    // The first section is the requests, with no heading over the card (t-4479: the frame starts with it); the agents follow.
    expect(host.querySelector('.phone-section')?.getAttribute('aria-label')).toBe('Needs you');
    expect(host.querySelector('.phone-section > .phone-section__title')?.textContent ?? '').not.toMatch(/^Needs you/);
    expect(host.querySelectorAll('.phone-list li').length).toBe(4);
  });

  it('says a low disk as one quiet line under the agents, not as a card on top', () => {
    draw('home');
    expect(host.querySelector('[data-disk-alerts]')).toBeNull();
    const line = host.querySelector('[data-disk-line]') as HTMLElement;
    expect(line.textContent).toContain('laptop');
    const order = [...host.querySelectorAll('[id^="phone-ask-"], .phone-list, [data-disk-line]')].map((el) => el.matches('[data-disk-line]') ? 'disk' : el.matches('.phone-list') ? 'agents' : 'ask');
    expect(order).toEqual(['ask', 'agents', 'disk']);
  });

  it('a tap right after the shown request was swapped answers nothing; after the dwell it answers the new one', async () => {
    const onResolve = draw('home', asks);
    await dwell();
    act(() => { allows()[0]!.click(); });
    expect(onResolve).toHaveBeenLastCalledWith(expect.objectContaining({ id: 'n1/r1' }), true);
    draw('home', asks.slice(1), onResolve);
    act(() => { allows()[0]!.click(); });
    expect(onResolve).toHaveBeenCalledTimes(1);
    await dwell();
    act(() => { allows()[0]!.click(); });
    expect(onResolve).toHaveBeenCalledTimes(2);
    expect(onResolve).toHaveBeenLastCalledWith(expect.objectContaining({ id: 'n1/r2' }), true);
  });
});

describe('phone Needs you and Agents', () => {
  it('Needs you lists every request as a card with its own Allow, and no bar repeats one', () => {
    draw('needs');
    expect(cards()).toHaveLength(3);
    expect(allows()).toHaveLength(3);
    expect(host.querySelector('.phone-dock')).toBeNull();
    expect(host.textContent).not.toContain('Answer with the buttons at the bottom');
    expect(host.querySelector('.phone-list li')).toBeNull();
  });

  it('Agents lists the agents and no request', () => {
    draw('agents');
    expect(cards()).toHaveLength(0);
    expect(host.querySelectorAll('[data-agent-row]').length).toBe(4);
    expect(host.querySelector('h1')?.textContent).toBe('Agents');
  });
});

// t-4361 (UI round 4, R4-5; the round 3 close audit, gaps 5 and 6).
describe("the phone's Board", () => {
  it("opens a project's tasks under the bottom bar's word, with a choice of project, not the side panel's list", () => {
    act(() => root.render(<PhoneDetails tab="board" agents={fleet} machines={machines} boards={demoBoards} messages={[]} onOpen={() => undefined} onBack={() => undefined}
      bottom={<span data-bar />} />));
    expect(host.querySelector('h1')?.textContent).toBe('Projects');
    expect(host.textContent).not.toContain('No projects yet');
    const board = host.querySelector('[data-phone-board]') as HTMLElement;
    expect(board.textContent).toContain('Keep the session cookie across a restart');
    const pick = host.querySelector<HTMLSelectElement>('select[data-phone-board-project]') as HTMLSelectElement;
    expect([...pick.options].map((o) => o.textContent)).toEqual(['login-fix', 'api-tests']);
    act(() => { pick.value = 'demo-api-tests'; pick.dispatchEvent(new Event('change', { bubbles: true })); });
    expect(board.textContent).toContain('Run the API suite against the new schema');
    // A place of the bottom bar: no Back.
    expect(host.querySelector('button[aria-label="Back to the list"]')).toBeNull();
  });

  it('opens the selected Team from the views under the name, goes back from Tasks and drops it when the team is no longer available (t-10507)', () => {
    const drawBoard = (speaks: boolean, boards = demoBoards) => act(() => root.render(
      <TeamContext.Provider value={{ speaks: () => speaks, agents: fleet, online: new Set<string>() }}>
        <PhoneDetails tab="board" agents={fleet} machines={machines} boards={boards} messages={[]} onOpen={() => undefined} onBack={() => undefined} />
      </TeamContext.Provider>,
    ));
    const open = () => host.querySelector<HTMLButtonElement>('[data-phone-board] [data-project-views] [data-project-view="team"]');
    const page = () => host.querySelector('[data-project-team]');
    drawBoard(false);
    expect(open()).toBeNull();
    drawBoard(true, demoBoards.map(b => ({ ...b, teamWriter: null })));
    expect(open()).toBeNull();
    drawBoard(true);
    const pick = host.querySelector<HTMLSelectElement>('[data-phone-board-project]')!;
    act(() => { pick.value = 'demo-api-tests'; pick.dispatchEvent(new Event('change', { bubbles: true })); });
    expect(open()?.textContent).toContain('Team');
    act(() => open()!.click());
    expect(page()?.getAttribute('data-project-team')).toBe('demo-api-tests');
    expect(host.textContent).not.toContain('Project specialists');
    expect(open()?.getAttribute('aria-pressed')).toBe('true');
    const back = host.querySelector<HTMLButtonElement>('[data-phone-board] [data-project-view="columns"]')!;
    act(() => back.click());
    expect(page()).toBeNull();
    expect(back.getAttribute('aria-pressed')).toBe('true');
    expect(host.textContent).toContain('Run the API suite against the new schema');
    act(() => open()!.click());
    drawBoard(false);
    expect(page()).toBeNull();
    drawBoard(true);
    expect(page()).toBeNull();
    act(() => open()!.click());
    drawBoard(true, demoBoards.slice(0, 1));
    expect(page()).toBeNull();
    expect(host.textContent).toContain('Keep the session cookie across a restart');

    // The first role replaces the empty copy with the project's sole team-only board.
    act(() => open()!.click());
    const first = { ...demoBoards[0]!, teamOnly: true, writer: { id: 'm1', name: 'desk' } };
    drawBoard(true, [first]);
    expect(page()).not.toBeNull();
    drawBoard(true, [{ ...first, writer: { id: 'm2', name: 'other' } }]);
    expect(page()).toBeNull();

    // The hub copy can have no Team while the same project's machine board has one.
    const copy = { ...demoBoards[0]!, teamWriter: null };
    const local = { ...demoBoards[0]!, writer: { id: 'm1', name: 'desk' } };
    drawBoard(true, [copy, local]);
    expect(open()).toBeNull();
    const select = host.querySelector<HTMLSelectElement>('[data-phone-board-project]')!;
    expect(select.options[1]?.textContent).toContain('desk');
    act(() => { select.selectedIndex = 1; select.dispatchEvent(new Event('change', { bubbles: true })); });
    act(() => open()!.click());
    expect(page()).not.toBeNull();
    drawBoard(true, [demoBoards[0]!]);
    expect(page()).toBeNull();
  });

  it('offers Flow among the views on PhoneBoard even when no flow is running yet (t-6971, t-10507)', () => {
    const emptySource = { ...fixedFlowSource('other', Date.now()), enable: async () => {} };
    act(() => root.render(
      <FlowContext.Provider value={emptySource}>
        <PhoneDetails tab="board" agents={fleet} machines={machines} boards={demoBoards} messages={[]} onOpen={() => undefined} onBack={() => undefined}
          bottom={<span data-bar />} />
      </FlowContext.Provider>,
    ));
    const btn = host.querySelector<HTMLButtonElement>('[data-phone-board] [data-project-view="flow"]');
    expect(btn).not.toBeNull();
    act(() => btn!.click());
    expect(host.querySelector('[data-phone-flow]')).not.toBeNull();
    expect(host.querySelector('[data-flow-page="none"]')).not.toBeNull();
  });
});

describe("the phone's Agents", () => {
  it("is the window's agent list: a filter, the four groupings, short rows", () => {
    draw('agents');
    expect(host.querySelector('.phone__main input[type=search]')).not.toBeNull();
    expect([...host.querySelectorAll('[role=tablist] [role=tab]')].map((x) => x.textContent)).toEqual(['Machine', 'Project', 'Agent', 'State']);
    expect(host.querySelectorAll('[data-agent-row]').length).toBe(4);
  });

  it('has Search in the top bar of every list screen', () => {
    for (const view of ['home', 'needs', 'agents'] as const) {
      draw(view);
      expect(host.querySelector('.phone__top button[aria-label="Search"]')).not.toBeNull();
    }
  });
});
