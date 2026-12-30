// @vitest-environment jsdom
// t-4269 (UI round 3, R3-8; the t-4232 gap audit item 3, notes-199.md): the phone as the frame draws it. The bottom bar is Home, Needs
// you (with its count), Agents, Board and More (a page of its own since t-4421). Home starts with the
// first request once, as a card with its wide Allow, then "N more in Needs you" and the agents, with a low disk as one quiet line under
// them; no stat tiles and no second copy of the request in a bar at the bottom. Needs you lists every request as a card; Agents lists
// the machines and their agents. The bar at the bottom for a request stays on an agent's own screen.
import { BoardEditContext } from '../components/boardContexts';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ApprovalModel, MachineModel } from '../net/view';
import { PhoneDetails, PhoneHome } from './Phone';
import { DOCK_DWELL_MS } from './PhoneRequests';
import { demoBoards } from '../fixtures';
import { TeamContext } from '../components/teamSource';
import { FlowContext } from '../flows/flowSource';
import { fixedFlowSource } from '../flows/flowDemo';
import { openedMoreFrom, phoneProjectHash, phoneScreen } from './nav';
import { removeProject, resetProjectList } from '../net/projectList';
import { preloadBoard } from '../shell/DeferredBoard';

// A project's pages come on their own (t-15604): in before the first draw, as once the window is idle.
beforeAll(preloadBoard);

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
const draw = (view: 'home' | 'needs' | 'agents' | 'more', approvals = asks, onResolve = vi.fn(async () => undefined)) => {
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
    for (const view of ['agents', 'more'] as const) {
      act(() => root.render(<PhoneHome view={view} agents={fleet} machines={machines} approvals={asks} link="live" onOpen={() => undefined} onCommand={onCommand} />));
      expect(controls()).toEqual(['Search', 'Choose theme']);
    }
    act(() => root.render(<PhoneDetails tab="board" agents={fleet} machines={machines} boards={demoBoards} messages={[]} onOpen={() => undefined} onBack={() => undefined}
      onCommand={onCommand} bottom={<a href="#/board">Board</a>} />));
    // t-16326: a project's page has the arrow to the list of projects and the project's name there, and Search after them.
    expect(top().querySelector('h1')?.textContent).toBe('login-fix');
    expect(top().querySelector('select')?.title).toBe('login-fix');
    expect(controls()).toEqual(['Back to the list of projects', 'Search']); // the theme is in ⋯, as More above
    act(() => { (top().querySelector('button[aria-label="Search"]') as HTMLButtonElement).click(); });
    expect(onCommand).toHaveBeenCalledTimes(1);
  });

  // t-11613 (the maintainer: nothing he used gets harder to reach): More left the bar, so every place of the bar has it in its header,
  // one tap away as the bar's tab was; More itself leads back to Home instead, and Needs you is Home.
  it('has More on every place of the bar, Home, Agents, Projects and Team chat', () => {
    const more = () => top().querySelector('[data-phone-more-link]')?.getAttribute('href');
    for (const view of ['home', 'needs', 'agents'] as const) {
      act(() => root.render(<PhoneHome view={view} agents={fleet} machines={machines} approvals={asks} link="live" onOpen={() => undefined} />));
      expect(more()).toBe('#/more');
    }
    act(() => root.render(<PhoneHome view="more" agents={fleet} machines={machines} approvals={asks} link="live" onOpen={() => undefined} />));
    expect(more()).toBeUndefined();
    for (const tab of ['board', 'messages'] as const) {
      act(() => root.render(<PhoneDetails tab={tab} agents={fleet} machines={machines} boards={demoBoards} messages={[]} onOpen={() => undefined} onBack={() => undefined}
        bottom={<a href="#/board">Board</a>} />));
      expect(more()).toBe('#/more');
    }
    act(() => root.render(<PhoneDetails tab="usage" agents={fleet} machines={machines} boards={[]} messages={[]} onOpen={() => undefined} onBack={() => undefined} />));
    expect(more()).toBeUndefined();
  });

  it('keeps Back, and no Search, on the screens More opens', () => {
    act(() => root.render(<PhoneDetails tab="usage" agents={fleet} machines={machines} boards={[]} messages={[]} onOpen={() => undefined} onBack={() => undefined} onCommand={() => undefined} />));
    expect(controls()).toEqual(['Back to More']);
  });
});

describe("the phone's bottom bar", () => {
  // ADR-0024 Amendment C, S7a (t-11055): the six places' five, Settings in Home's header, More out of the bar.
  it('is Home with the Needs you count, Agents, Projects, Team chat and Machines, the screen shown marked', () => {
    draw('agents');
    const items = [...bar().children] as HTMLElement[];
    expect(items.map((el) => el.getAttribute('data-phone-tab'))).toEqual(['home', 'agents', 'projects', 'chat', 'machines']);
    expect(items.map((el) => el.getAttribute('href'))).toEqual(['#/', '#/agents', '#/board', '#/messages', '#/machines']);
    // Home carries the one count, the attention badge (agent-272's read, F1: principle 4); the other places carry none, however many
    // agents run.
    expect(items[0]?.getAttribute('aria-label')).toBe('Home, 3 need you');
    expect(items[0]?.textContent).toBe('Home 3');
    expect(items[0]?.querySelector('.phone__badge')?.textContent).toBe('3');
    expect(items.slice(1).map((el) => el.querySelector('.phone__badge'))).toEqual([null, null, null, null]);
    expect(items.slice(1).map((el) => el.getAttribute('aria-label'))).toEqual([null, null, null, null]);
    expect(items[1]?.getAttribute('aria-current')).toBe('page');
    expect(items[0]?.getAttribute('aria-current')).toBeNull();
    // Search and Settings are in the screens' headers, not in the bar; More is not a tab any more.
    expect(bar().textContent).not.toContain('Search');
    expect(bar().textContent).not.toContain('More');
  });

  it("marks no place on More, which leads back to Home, and puts Settings and More in Home's header", () => {
    draw('home');
    const top = host.querySelector('.phone__top') as HTMLElement;
    expect(top.querySelector('[data-phone-settings]')?.getAttribute('href')).toBe('#/device');
    expect(top.querySelector('[data-phone-more-link]')?.getAttribute('href')).toBe('#/more');
    expect(top.querySelector('a[href="#/"]')).toBeNull();
    act(() => root.render(<PhoneHome view="more" agents={fleet} machines={machines} approvals={asks} link="live" onOpen={() => undefined} />));
    expect(bar().querySelector('[aria-current="page"]')).toBeNull();
    expect(host.querySelector('.phone__top a[href="#/"]')?.getAttribute('aria-label')).toBe('Back to Home');
    expect(host.querySelector('[data-phone-settings]')).toBeNull();
  });
});

describe('phone Home', () => {
  // t-11613 (agent-272's decision B): Needs you is Home's list, one tap on the bar away, as the desktop Home's queue since S5c.
  it('starts with every request, each a card with Allow, then the agents', () => {
    draw('home');
    expect(cards()).toHaveLength(3);
    expect(allows()).toHaveLength(3);
    expect(host.querySelector('.phone-dock')).toBeNull();
    expect(host.querySelector('.fleet-summary')).toBeNull();
    expect(host.querySelector('[data-phone-needs-unfold]')).toBeNull();
    expect(host.querySelector('a[href="#/needs"]')).toBeNull();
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
    expect(order).toEqual(['ask', 'ask', 'ask', 'agents', 'disk']);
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
  it.each(['request', 'agent', 'touch'])('expands Home in place and keeps keyboard focus off decision buttons (%s)', async (mode) => {
    const ids = ['a', 'b', 'c', 'd', 'e'];
    const many = ids.map(id => agent(id, { state: 'needs-you' }));
    const approvals = ids.slice(0, mode === 'agent' ? 3 : 5).map(id => ask(id, 'n1/' + id));
    const onResolve = vi.fn();
    act(() => root.render(<PhoneHome view="home" agents={many} machines={machines} approvals={approvals}
      onResolve={onResolve} link="live" onOpen={() => undefined} />));
    const more = host.querySelector<HTMLButtonElement>('[data-phone-needs-unfold]')!;
    const list = more.previousElementSibling!;
    const before = [...list.children];
    expect(before).toHaveLength(3);
    more.focus();
    act(() => { more.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: mode === 'touch' ? 1 : 0 })); });
    await dwell();
    expect(list.children).toHaveLength(5);
    before.forEach((card, i) => expect(list.children[i]).toBe(card));
    expect(onResolve).not.toHaveBeenCalled();
    const first = list.children[3]!;
    if (mode === 'touch') expect(first.contains(document.activeElement)).toBe(false);
    else {
      expect(document.activeElement === first).toBe(true);
      expect(first.matches('button, a, [role=button]')).toBe(false);
      expect(first.getAttribute('tabindex')).toBe('-1');
    }
  });

  it('folds more than three requests to three and "Show N more", which unfolds them in place', () => {
    const five = ['a', 'b', 'c', 'd', 'e'];
    const many = five.map((x) => agent(`m${x}`, { state: 'needs-you' }));
    const draw5 = (view: 'home' | 'needs') => act(() => root.render(<PhoneHome view={view} agents={many} machines={machines} approvals={five.map((x) => ask(`q${x}`, `n1/m${x}`))}
      onResolve={vi.fn(async () => undefined)} link="live" onOpen={() => undefined} />));
    draw5('home');
    expect(cards()).toHaveLength(3);
    const unfold = host.querySelector('[data-phone-needs-unfold]') as HTMLButtonElement;
    expect(unfold.textContent).toBe('Show 2 more');
    act(() => unfold.click());
    expect(cards()).toHaveLength(5);
    expect(host.querySelector('[data-phone-needs-unfold]')).toBeNull();
    expect(window.location.hash).toBe('');
  });

  it('opens Needs you (#/needs) as Home with every request unfolded: no Back, Home marked, no bar repeats one', () => {
    act(() => root.unmount()); root = createRoot(host);
    const five = ['a', 'b', 'c', 'd', 'e'];
    const many = five.map((x) => agent(`m${x}`, { state: 'needs-you' }));
    act(() => root.render(<PhoneHome view="needs" agents={many} machines={machines} approvals={five.map((x) => ask(`q${x}`, `n1/m${x}`))}
      onResolve={vi.fn(async () => undefined)} link="live" onOpen={() => undefined} />));
    expect(cards()).toHaveLength(5);
    expect(allows()).toHaveLength(5);
    expect(host.querySelector('h1')?.textContent).toBe('Home');
    expect(host.querySelector('.phone__top a[href="#/"]')).toBeNull();
    expect(bar().querySelector('[aria-current="page"]')?.getAttribute('data-phone-tab')).toBe('home');
    expect(host.querySelector('.phone-dock')).toBeNull();
    expect(host.textContent).not.toContain('Answer with the buttons at the bottom');
  });

  it('says on Needs you (#/needs) that nothing needs you when nothing waits', () => {
    act(() => root.render(<PhoneHome view="needs" agents={[agent('d')]} machines={machines} approvals={[]} link="live" onOpen={() => undefined} />));
    expect(cards()).toHaveLength(0);
    expect(host.textContent).toContain('Nothing needs you');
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
  it("opens a project's tasks under its own name, which chooses another project, with an arrow to the list of them", () => {
    act(() => root.render(<PhoneDetails tab="board" agents={fleet} machines={machines} boards={demoBoards} messages={[]} onOpen={() => undefined} onBack={() => undefined}
      bottom={<span data-bar />} />));
    // t-16326: the name, its choice and the arrow are in the bar itself, not in a row of their own under "Projects".
    expect(host.querySelector('.phone__top h1')?.textContent).toBe('login-fix');
    expect(host.querySelector('.phone__top select[data-phone-board-project]')).not.toBeNull();
    act(() => host.querySelector<HTMLButtonElement>('.phone__top [data-phone-projects]')?.click());
    expect(window.location.hash).toBe('#/projects/*');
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

  it('lists every project with its tasks one step back, opens one, and puts a removed one back (t-16326)', () => {
    localStorage.clear(); resetProjectList(); window.location.hash = '';
    act(() => root.render(<PhoneDetails tab="board" project="*" agents={fleet} machines={machines} boards={demoBoards} messages={[]} onOpen={() => undefined} onBack={() => undefined} bottom={<span data-bar />} />));
    expect(host.querySelector('h1')?.textContent).toBe('Projects');
    const rows = () => [...host.querySelectorAll<HTMLElement>('[data-phone-project-list] .kit-row')];
    expect(rows().map((r) => r.querySelector('b')?.textContent)).toEqual(['login-fix', 'api-tests']);
    expect(rows()[0]?.textContent).toMatch(/\d+ tasks · \d+ doing/);
    act(() => rows()[1]?.click());
    expect(window.location.hash).toBe('#/projects/demo-api-tests/tasks');
    act(() => removeProject('demo-login'));
    act(() => host.querySelector<HTMLButtonElement>('[data-phone-project-list] button[aria-label*="login-fix"]')?.click());
    expect(rows().map((r) => r.querySelector('b')?.textContent)).toEqual(['login-fix', 'api-tests']);
    localStorage.clear(); resetProjectList(); window.location.hash = '';
  });

  it("opens a card's agent from the card, and Review while that agent waits for the person (t-16326)", () => {
    localStorage.clear(); window.location.hash = '';
    const opened = vi.fn();
    const held = { ...demoBoards[0]!.tasks[0]!, status: 'claimed' as const, owner: 'claude · amber', ownerId: 'a1', context: { agentId: 'a1', path: '', branch: '', online: true, conversation: false } };
    for (const ownerState of ['working', 'needs-you'] as const) {
      act(() => root.render(<PhoneDetails tab="board" agents={fleet} machines={machines} boards={[{ ...demoBoards[0]!, tasks: [{ ...held, ownerState }] }]} messages={[]} onOpen={opened} onBack={() => undefined} bottom={<span data-bar />} />));
      act(() => host.querySelector<HTMLButtonElement>('[data-lane-tab="doing"]')?.click());
      expect(!!host.querySelector('[data-board-answer]')).toBe(ownerState === 'needs-you');
      act(() => host.querySelector<HTMLButtonElement>('[data-board-holder] button')?.click());
    }
    expect(opened.mock.calls).toEqual([['a1'], ['a1']]);
  });

  it('adds a task from the + beside the name, from any tab of the project (t-16326)', () => {
    localStorage.clear(); window.location.hash = '';
    const board = { ...demoBoards[0]!, shared: true };
    act(() => root.render(<BoardEditContext.Provider value={{ edit: async () => undefined, read: async () => ({}) } as never}>
      <PhoneDetails tab="board" project={board.projectId} page="overview" agents={fleet} machines={machines} boards={[board]} messages={[]} onOpen={() => undefined} onBack={() => undefined} bottom={<span data-bar />} />
    </BoardEditContext.Provider>));
    act(() => host.querySelector<HTMLButtonElement>('.phone__top [data-board-add-task]')?.click());
    expect(document.querySelector('[data-board-task-dialog] form')).not.toBeNull();
    // The address goes along: a reload or Back is not on the tab the + was pressed on.
    expect(window.location.hash).toBe(phoneProjectHash(board.projectId, 'columns'));
  });

  it("shows the + on a machine's own board only when the machine takes the edit, as its columns do (t-16326)", () => {
    localStorage.clear(); window.location.hash = '';
    const edit = async () => undefined;
    const board = { ...demoBoards[0]!, shared: false, writer: { id: 'desk', name: 'desk' } };
    const plus = (editing: object) => {
      act(() => root.render(<BoardEditContext.Provider value={editing as never}>
        <PhoneDetails tab="board" agents={fleet} machines={machines} boards={[board]} messages={[]} onOpen={() => undefined} onBack={() => undefined} bottom={<span data-bar />} />
      </BoardEditContext.Provider>));
      return host.querySelector('.phone__top [data-board-add-task]');
    };
    expect(plus({ edit })).toBeNull();
    expect(plus({ edit, machine: () => ({}) })).toBeNull();
    expect(plus({ edit, machine: () => ({ edit }) })).not.toBeNull();
  });

  // agent-38's find in WebKit: after a reload the page stood on the project's shared board, without the machine's Team and +.
  it("comes back to the machine's board that was chosen, after a reload, by a link and by Back (t-16326)", () => {
    localStorage.clear(); window.location.hash = '';
    const one = demoBoards[0]!, other = demoBoards[1]!;
    const boards = [one, { ...one, writer: { id: 'desk', name: 'desk' } }, other];
    const open = (project?: string, list = boards) => {
      act(() => root.unmount());
      root = createRoot(host);
      act(() => root.render(<PhoneDetails tab="board" {...(project ? { project } : {})} page="overview" agents={fleet} machines={machines} boards={list} messages={[]} onOpen={() => undefined} onBack={() => undefined} bottom={<span data-bar />} />));
      return host.querySelector('select[data-phone-board-project]') as HTMLSelectElement;
    };
    const shown = (project?: string, list?: typeof boards) => { const s = open(project, list); return s.selectedOptions[0]?.textContent; };
    const choose = (i: number) => { const s = open(one.projectId); act(() => { s.selectedIndex = i; s.dispatchEvent(new Event('change', { bubbles: true })); }); };
    expect(shown(one.projectId)).toBe(one.project);
    choose(1);
    expect(shown(one.projectId)).toBe(`${one.project} · desk`);
    expect(shown()).toBe(`${one.project} · desk`);
    choose(2); // another project, then Back to the address of the first
    expect(shown()).toBe(other.project);
    expect(shown(one.projectId)).toBe(`${one.project} · desk`);
    // The window reads its own key as a project's id.
    expect(localStorage.getItem('agora.shell.board.last')).toBe(other.projectId);
    expect(shown(one.projectId, [one, other])).toBe(one.project); // the machine's board is gone
    choose(0);
    expect(shown(one.projectId)).toBe(one.project);
    localStorage.setItem('agora.phone.boards', '{"not":"a list"}');
    expect(shown(one.projectId)).toBe(one.project);
  });

  // agent-38's second find in WebKit: the address said Team, the page stood on Tasks.
  it("stays on the tab when another project or board that has it is chosen, and comes to Tasks where it is missing (t-16326)", () => {
    localStorage.clear(); window.location.hash = '';
    const one = { ...demoBoards[0]!, shared: true }, other = { ...demoBoards[1]!, shared: true }, bare = { ...other, projectId: 'bare', project: 'bare' };
    const boards = [one, { ...one, writer: { id: 'desk', name: 'desk' } }, other, bare];
    const show = (project: string) => act(() => root.render(<TeamContext.Provider value={{ speaks: (b: { projectId?: string }) => b.projectId !== bare.projectId, agents: fleet, online: new Set<string>() } as never}>
      <PhoneDetails tab="board" project={project} page="team" agents={fleet} machines={machines} boards={boards} messages={[]} onOpen={() => undefined} onBack={() => undefined} bottom={<span data-bar />} />
    </TeamContext.Provider>));
    const choose = (i: number) => act(() => { const s = host.querySelector('select[data-phone-board-project]') as HTMLSelectElement; s.selectedIndex = i; s.dispatchEvent(new Event('change', { bubbles: true })); });
    const tab = () => host.querySelector('[data-project-view][aria-current="page"]')?.getAttribute('data-project-view');
    show(one.projectId);
    expect(tab()).toBe('team');
    choose(1); // the machine's board of the same project: the address does not move
    expect(tab()).toBe('team');
    choose(2);
    show(other.projectId);
    expect(tab()).toBe('team');
    choose(3);
    show(bare.projectId);
    expect(tab()).toBe('columns');
    show(one.projectId); // Back
    expect(tab()).toBe('team');
  });

  it("goes back from More to the project its ⋯ was pressed on, and Home when More is reached any other way (t-16326)", () => {
    const go = (hash: string) => { window.history.pushState(null, '', hash); window.dispatchEvent(new Event('hashchange')); };
    const back = () => { draw('more'); const a = host.querySelector<HTMLAnchorElement>('.phone__top a.phone-iconbtn'); return [a?.getAttribute('href'), a?.getAttribute('aria-label')]; };
    for (const from of ['#/projects/p/team', '#/board/flow']) {
      openedMoreFrom(from);
      go('#/more');
      expect(back()).toEqual([from, 'Back to the project']);
    }
    // A link to More later in the same visit, and the ⋯ of a place that is no project.
    go('#/agents');
    go('#/more');
    expect(back()).toEqual(['#/', 'Back to Home']);
    openedMoreFrom('#/agents');
    go('#/more');
    expect(back()).toEqual(['#/', 'Back to Home']);
    window.history.replaceState(null, '', '#/');
  });

  // F518664 (t-13484): taken off the list in another window, a project stayed the one the phone opened on.
  it('does not open on a project the person took off their list, keeps it under Removed, and puts it back', () => {
    localStorage.clear(); resetProjectList();
    const show = (boards = demoBoards, project?: string) => act(() => root.render(<PhoneDetails tab="board" {...(project ? { project } : {})} agents={fleet} machines={machines} boards={boards} messages={[]}
      onOpen={() => undefined} onBack={() => undefined} bottom={<span data-bar />} />));
    const pick = () => host.querySelector('select[data-phone-board-project]') as HTMLSelectElement;
    const notice = () => host.querySelector('[data-phone-board-removed]');
    show();
    expect(pick().selectedOptions[0]?.textContent).toBe('login-fix');
    expect(notice()).toBeNull();
    act(() => removeProject('demo-login'));
    expect(pick().selectedOptions[0]?.textContent).toBe('api-tests');
    expect([...pick().querySelectorAll('optgroup[label="Removed"] option')].map((o) => o.textContent)).toEqual(['login-fix']);
    expect(notice()).toBeNull();
    show(demoBoards, 'demo-login'); // a link still opens it
    expect(pick().selectedOptions[0]?.textContent).toBe('login-fix');
    expect(notice()?.textContent).toContain('You took this project off your list.');
    act(() => (notice()?.querySelector('button') as HTMLButtonElement).click());
    expect(notice()).toBeNull();
    expect(pick().querySelector('optgroup')).toBeNull();
    act(() => removeProject('demo-login'));
    show(demoBoards.filter((b) => b.projectId === 'demo-login')); // the only one: shown, and said
    expect(notice()).not.toBeNull();
    localStorage.clear(); resetProjectList();
  });

  // S7b (t-11055): a project's tabs are the window's row, in its order, each a link to the window's address; nothing is in a menu.
  it("shows the window's tabs as one row of links, opens on Tasks, and names each tab's address as the window does", () => {
    localStorage.clear(); // the project chosen in an earlier test
    act(() => root.render(<PhoneDetails tab="board" agents={fleet} machines={machines} boards={demoBoards} messages={[]} onOpen={() => undefined} onBack={() => undefined}
      bottom={<span data-bar />} />));
    const tabs = [...host.querySelectorAll<HTMLAnchorElement>('[data-phone-board] nav.kit-tabs [data-project-view]')];
    expect(tabs.map((a) => a.getAttribute('data-project-view'))).toEqual(['overview', 'columns', 'workspaces', 'changes']);
    expect(tabs.map((a) => a.getAttribute('href'))).toEqual(['#/projects/demo-login', '#/projects/demo-login/tasks', '#/projects/demo-login/workspaces', '#/projects/demo-login/changes']);
    expect(host.querySelector('[data-project-view][aria-current="page"]')?.getAttribute('data-project-view')).toBe('columns');
    expect(host.querySelector('[data-phone-board] [role="menu"], [data-phone-board] [aria-haspopup]:not([data-phone-board-show], [data-task-id] *)')).toBeNull();
  });

  it('opens the tab its address names: Overview with what waits, Changes with this project\'s folders only', () => {
    const draw = (page: 'overview' | 'changes') => act(() => root.render(<PhoneDetails tab="board" project="demo-login" page={page} agents={[
      agent('a', { projectId: 'demo-login', state: 'needs-you', filesChanged: 3, branch: 'fix' }),
      agent('b', { projectId: 'demo-api-tests', filesChanged: 5, branch: 'api' }),
    ]} approvals={[]} machines={machines} boards={demoBoards} messages={[]} onOpen={() => undefined} onBack={() => undefined} bottom={<span data-bar />} />));
    draw('overview');
    expect(host.querySelector('[data-project-view][aria-current="page"]')?.getAttribute('data-project-view')).toBe('overview');
    expect(host.querySelector('[data-phone-page="overview"] [data-project-overview]')).not.toBeNull();
    draw('changes');
    expect(host.querySelector('[data-project-view][aria-current="page"]')?.getAttribute('data-project-view')).toBe('changes');
    expect(host.querySelector('[data-project-view="changes"] .kit-tabs__count')?.textContent).toBe('1');
    const shown = host.querySelector('[data-phone-page="changes"]')?.textContent ?? '';
    expect(shown).toContain('3');
    expect(shown).not.toContain('5 files');
  });

  it('opens the selected Team from the tabs under the name, goes back from Tasks and drops it when the team is no longer available (t-10507, S7b)', () => {
    const drawBoard = (speaks: boolean, boards = demoBoards) => act(() => root.render(
      <TeamContext.Provider value={{ speaks: () => speaks, agents: fleet, online: new Set<string>() }}>
        <PhoneDetails tab="board" agents={fleet} machines={machines} boards={boards} messages={[]} onOpen={() => undefined} onBack={() => undefined} />
      </TeamContext.Provider>,
    ));
    const open = () => host.querySelector<HTMLAnchorElement>('[data-phone-board] nav.kit-tabs [data-project-view="team"]');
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
    expect(open()?.getAttribute('aria-current')).toBe('page');
    const back = host.querySelector<HTMLAnchorElement>('[data-phone-board] [data-project-view="columns"]')!;
    act(() => back.click());
    expect(page()).toBeNull();
    expect(back.getAttribute('aria-current')).toBe('page');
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

  it('opens the same project’s tasks from a flow with no matching work in To do', () => {
    const name = 'w'.repeat(64);
    const source = { ...fixedFlowSource('demo-login', Date.now(), { name }), matchingTasks: () => 0, backlogTasks: () => 1 };
    act(() => root.render(
      <FlowContext.Provider value={source}>
        <PhoneDetails tab="board" project="demo-login" page="flow" agents={fleet} machines={machines} boards={demoBoards}
          messages={[]} onOpen={() => undefined} onBack={() => undefined} bottom={<span data-bar />} />
      </FlowContext.Provider>,
    ));
    expect(host.querySelector('[data-phone-flow] [data-flow-chosen] b')?.textContent).toBe(name);
    act(() => host.querySelector<HTMLButtonElement>('[data-flow-no-todo] button')!.click());
    expect(host.querySelector('[data-phone-flow]')).toBeNull();
    expect(host.querySelector('[data-board-frame] .flow-line__name')?.textContent).toContain(name);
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

it.each(['list', 'board', 'single', 'pointer'])('keeps the restored project in reach (%s)', mode => {
  localStorage.clear(); resetProjectList();
  try {
    removeProject('demo-login');
    const boards = mode === 'single' ? demoBoards.filter(b => b.projectId === 'demo-login') : demoBoards;
    const project = mode === 'list' || mode === 'pointer' ? '*' : 'demo-login';
    act(() => root.render(<PhoneDetails tab="board" project={project} agents={fleet} machines={machines} boards={boards}
      messages={[]} onOpen={() => undefined} onBack={() => undefined} bottom={<span />} />));
    const put = host.querySelector<HTMLButtonElement>('button[aria-label*="login-fix"]')!;
    put.focus();
    act(() => { put.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: mode === 'pointer' ? 1 : 0 })); });
    expect(put.isConnected).toBe(false);
    const target = project === '*' ? [...host.querySelectorAll('button.kit-row')].find(row => row.textContent?.includes('login-fix'))
      : host.querySelector(mode === 'single' ? 'h1' : '[data-phone-board-project]');
    expect(target).toBeTruthy();
    expect(document.activeElement === target).toBe(mode !== 'pointer');
  } finally { localStorage.clear(); resetProjectList(); }
});
