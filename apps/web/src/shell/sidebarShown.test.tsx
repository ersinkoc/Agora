// @vitest-environment jsdom
// t-4267 (UI round 3, R3-6; the t-4232 gap audit, item 1): the right sidebar never repeats the request the main area shows (Home's first
// request, Needs you's chosen one, or with none chosen all of them); it lists the others, or says nothing else waits. Whether it is open
// is remembered per place once the person opens or folds it there; a place with no choice keeps the default, open, except a quiet Home
// (ADR-0024 Amendment B, K5).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { ApprovalModel } from '../net/view';
import { forgetLoaded } from '../layout/store';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';
import { mainNeeds, withoutMain } from './sidebarShown';
import { loadSidebarChoices, saveSidebarChoices } from './nav';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name: `claude · ${id.slice(3)}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'shop', state: 'needs-you', preview: '', terminal: true, ...over });
const ask = (id: string, agentId: string, expiresAtMs = 0): ApprovalModel =>
  ({ id, node: 'n1', localId: id, agentId, agentName: '', machineName: 'laptop', action: 'Edit', detail: `${id}.rs`, expiresAtMs }) as ApprovalModel;
const fleet = [agent('n1/a'), agent('n1/b'), agent('n1/c', { state: 'working' })];
const two = [ask('r1', 'n1/a', 1000), ask('r2', 'n1/b', 2000)];

describe('what the main area shows of what needs you', () => {
  it("is Home's first request, Needs you's chosen one, all of Needs you with none chosen, and nothing elsewhere", () => {
    expect([...mainNeeds('home', undefined, two, fleet)!.approvals]).toEqual(['r1']);
    expect([...mainNeeds('needs', 'r2', two, fleet)!.approvals]).toEqual(['r2']);
    expect(mainNeeds('needs', undefined, two, fleet)?.all).toBe(true);
    expect(mainNeeds('board', undefined, two, fleet)).toBeUndefined();
    expect(mainNeeds('home', undefined, [], [agent('n1/c', { state: 'working' })])).toBeUndefined();
  });

  it('leaves the sidebar the others: the request, and its agent, not again', () => {
    const left = withoutMain(mainNeeds('home', undefined, two, fleet), { approvals: two, attention: fleet.filter((a) => a.state === 'needs-you') });
    expect(left.approvals.map((x) => x.id)).toEqual(['r2']);
    expect(left.attention.map((a) => a.id)).toEqual(['n1/b']);
    const none = withoutMain(mainNeeds('needs', undefined, two, fleet), { approvals: two, attention: fleet });
    expect([none.approvals.length, none.attention.length]).toEqual([0, 0]);
  });
});

describe('the sidebar open state per place', () => {
  it('is read back as stored, ignoring what is not a place or not a yes/no', () => {
    const kv = new Map<string, string>();
    const store = { getItem: (k: string) => kv.get(k) ?? null, setItem: (k: string, v: string) => { kv.set(k, v); } };
    saveSidebarChoices({ board: false, office: false }, store);
    expect(loadSidebarChoices(store)).toEqual({ board: false, office: false });
    kv.set('agora.shell.sidebar.v1', JSON.stringify({ board: false, nowhere: true, home: 'yes' }));
    expect(loadSidebarChoices(store)).toEqual({ board: false });
  });
});

describe('the window shell', () => {
  let host: HTMLElement;
  let root: Root;
  beforeEach(() => {
    setLanguage('en');
    vi.useFakeTimers();
    localStorage.clear();
    Object.defineProperty(window, 'innerWidth', { configurable: true, value: 1600 });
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
  const draw = (approvals: ApprovalModel[], agents = fleet) => act(() => root.render(<Console agents={agents} machines={[]} approvals={approvals} messages={[]} terminalFor={() => demoSource('x')}
    onOpen={() => {}} onResolve={() => {}} link="live" shell />));
  const side = () => document.querySelector('.shell-end') as HTMLElement;
  const sideAsks = () => [...side().querySelectorAll('section.approval-req')].map((c) => c.textContent ?? '');
  const go = (name: string) => act(() => { ([...document.querySelectorAll('nav.shell-bar button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent ?? '').startsWith(name)) as HTMLButtonElement).click(); });
  const sidebarSwitch = () => document.querySelector('[data-sidebar-switch]') as HTMLButtonElement;

  it("on Home lists only the requests after Home's first, and says nothing else waits when there is only that one", async () => {
    localStorage.setItem('agora.shell.place', 'home');
    draw(two);
    await act(async () => { await vi.advanceTimersByTimeAsync(300); });
    expect(side().getAttribute('data-open')).toBe('true');
    expect(sideAsks().some((x) => x.includes('r1.rs'))).toBe(false);
    expect(sideAsks().some((x) => x.includes('r2.rs'))).toBe(true);
    // Only claude · a waits now (b works): the sidebar has nothing else to list.
    draw(two.slice(0, 1), [agent('n1/a'), agent('n1/b', { state: 'working' }), agent('n1/c', { state: 'working' })]);
    await act(async () => { await vi.advanceTimersByTimeAsync(300); });
    expect(sideAsks()).toEqual([]);
    expect(side().textContent).toContain('Nothing else waits.');
  });

  it('remembers it folded on Board, open on Home, across places and a reload', async () => {
    localStorage.setItem('agora.shell.place', 'board');
    draw([]);
    expect(side().getAttribute('data-open')).toBe('true'); // the default: open
    act(() => sidebarSwitch().click());
    expect(side().getAttribute('data-open')).toBe('false');
    go('Home');
    expect(side().getAttribute('data-open')).toBe('true');
    go('Projects');
    expect(side().getAttribute('data-open')).toBe('false');
    act(() => root.unmount());
    root = createRoot(host);
    forgetLoaded();
    draw([]);
    expect(side().getAttribute('data-open')).toBe('false');
    expect(JSON.parse(localStorage.getItem('agora.shell.sidebar.v1') ?? '{}')).toEqual({ board: false });
  });

  // ADR-0024 Amendment B (K5): Home's sidebar starts as its rail when it would only say "Nothing else waits"; the choice is made as Home
  // is entered, and the person's own choice there wins.
  it('starts as its rail on a quiet Home, open on a Home with more than its one request, and keeps the person choice', async () => {
    const quiet = [agent('n1/a'), agent('n1/b', { state: 'working' }), agent('n1/c', { state: 'working' })];
    localStorage.setItem('agora.shell.place', 'home');
    draw(two.slice(0, 1), quiet);
    expect(side().getAttribute('data-open')).toBe('false');
    // A second request arrives while the person looks: the sidebar does not open by itself.
    draw(two);
    expect(side().getAttribute('data-open')).toBe('false');
    // Entered again with two requests waiting, it starts open.
    go('Projects');
    go('Home');
    expect(side().getAttribute('data-open')).toBe('true');
    // The person folds it on Home: that wins from now on, also with news.
    act(() => sidebarSwitch().click());
    go('Projects');
    go('Home');
    expect(side().getAttribute('data-open')).toBe('false');
    expect(JSON.parse(localStorage.getItem('agora.shell.sidebar.v1') ?? '{}')).toMatchObject({ home: false });
  });
});
