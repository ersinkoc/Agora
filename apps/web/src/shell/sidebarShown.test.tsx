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
  // t-11053 (ADR-0024 Amendment C): Home's list is the whole queue, so on Home the sidebar has nothing of it left to say.
  it("is all of it on Home while anything waits, and nothing elsewhere", () => {
    expect(mainNeeds('home', two, fleet)?.all).toBe(true);
    expect(mainNeeds('home', [], fleet)?.all).toBe(true);
    expect(mainNeeds('board', two, fleet)).toBeUndefined();
    expect(mainNeeds('home', [], [agent('n1/c', { state: 'working' })])).toBeUndefined();
  });

  it('leaves the sidebar nothing on Home, and all of it elsewhere', () => {
    const none = withoutMain(mainNeeds('home', two, fleet), { approvals: two, attention: fleet });
    expect([none.approvals.length, none.attention.length]).toEqual([0, 0]);
    const all = withoutMain(mainNeeds('agents', two, fleet), { approvals: two, attention: fleet });
    expect([all.approvals.length, all.attention.length]).toEqual([2, 3]);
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
    onOpen={() => {}} onResolve={() => {}} link="live" />));
  const side = () => document.querySelector('.shell-end') as HTMLElement;
  const sideAsks = () => [...side().querySelectorAll('section.approval-req')].map((c) => c.textContent ?? '');
  const go = (name: string) => act(() => { ([...document.querySelectorAll('nav.shell-bar button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent ?? '').startsWith(name)) as HTMLButtonElement).click(); });
  const sidebarSwitch = () => document.querySelector('[data-sidebar-switch]') as HTMLButtonElement;

  // The maintainer's Q5 (2026-12-20, t-11691): Home's sidebar starts open again, without its Needs you (Home's list is the queue).
  it('starts open on Home without Needs you, and lists every request in another place', async () => {
    localStorage.setItem('agora.shell.place', 'home');
    draw(two);
    await act(async () => { await vi.advanceTimersByTimeAsync(300); });
    expect(side().getAttribute('data-open')).toBe('true');
    expect(document.getElementById('rail-needs')).toBeNull();
    expect(sideAsks()).toEqual([]);
    go('Agents');
    expect(side().getAttribute('data-open')).toBe('true');
    expect(sideAsks().some((x) => x.includes('r1.rs'))).toBe(true);
    expect(sideAsks().some((x) => x.includes('r2.rs'))).toBe(true);
  });

  it('remembers it folded on Board and on Home, across places and a reload', async () => {
    localStorage.setItem('agora.shell.place', 'board');
    draw([]);
    expect(side().getAttribute('data-open')).toBe('true'); // the default: open
    act(() => sidebarSwitch().click());
    expect(side().getAttribute('data-open')).toBe('false');
    go('Home');
    expect(side().getAttribute('data-open')).toBe('true'); // Home's default: open (Q5)
    // ADR-0024 Amendment D, move 2: on Home it opens as the quiet column, the panel icon's next click shows its subjects, and the one
    // after folds it.
    expect(host.querySelector('[data-home-quiet]')).not.toBeNull();
    act(() => sidebarSwitch().click());
    expect(side().getAttribute('data-open')).toBe('true');
    expect(host.querySelector('[data-home-quiet]')).toBeNull();
    act(() => sidebarSwitch().click());
    expect(side().getAttribute('data-open')).toBe('false');
    go('Projects');
    expect(side().getAttribute('data-open')).toBe('false');
    act(() => root.unmount());
    root = createRoot(host);
    forgetLoaded();
    draw([]);
    expect(side().getAttribute('data-open')).toBe('false');
    expect(JSON.parse(localStorage.getItem('agora.shell.sidebar.v1') ?? '{}')).toEqual({ board: false, home: false });
    go('Home');
    expect(side().getAttribute('data-open')).toBe('false'); // the person's choice on Home wins over its default
  });

  it('does not open on Home by itself when requests arrive or Home is entered again, once the person folded it there', async () => {
    localStorage.setItem('agora.shell.place', 'home');
    localStorage.setItem('agora.shell.sidebar.v1', JSON.stringify({ home: false }));
    draw(two.slice(0, 1));
    expect(side().getAttribute('data-open')).toBe('false');
    draw(two);
    expect(side().getAttribute('data-open')).toBe('false');
    go('Projects');
    go('Home');
    expect(side().getAttribute('data-open')).toBe('false');
  });
});
