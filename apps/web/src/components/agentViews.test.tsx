// @vitest-environment jsdom
// t-15603: the Agents list's views. What Classic says is still said by Card, a view is chosen in the list, and a chosen design is never lost.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { AgentResourcesV } from '../net/agentResources';
import { chooseListView, chooseWorkingDetail, LIST_VIEW_KEY, parseListView } from '../net/listView';
import type { MachineModel } from '../net/view';
import type { BoardModel } from '../net/view';
import { CardBoards } from './CardFace';
import { readCards, saveCards } from './cardLayouts';
import { Explorer } from './Explorer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { localStorage.clear(); setLanguage('en'); chooseListView('card'); chooseWorkingDetail(false); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); localStorage.clear(); });

const noop = () => {};
const now = Date.now();
const resources = { cpuPermille: 120, memoryBytes: 1288490189, memoryPeakBytes: 1610612736, processes: 4, outliving: 0, children: [], atMs: now } as unknown as AgentResourcesV;
const base = { machine: 'Laptop', machineId: 'laptop', workspace: '/w/shop', project: 'shop', projectId: 'p-shop', preview: '', accent: 'var(--agent-teal)', kind: 'codex',
  model: 'GPT-5', effort: 'high', since: now - 300_000, resources } as const;
const fleet: AgentTileModel[] = [
  { ...base, id: 'laptop/ask', name: 'Nova', state: 'needs-you' },
  { ...base, id: 'laptop/work', name: 'Vega', state: 'working', unreadMessages: 3, parentId: 'laptop/ask', parentName: 'Nova', skipsPermissions: true },
  { ...base, id: 'laptop/idle', name: 'Lyra', state: 'idle' },
];
const says: Record<string, string> = { 'laptop/ask': 'wants to change package.json', 'laptop/work': 'Running the tests' };
const machines = [{ id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 3, lastSeenMs: now }] as MachineModel[];
let opened: string[] = [];
const render = () => act(() => root.render(<Explorer embedded by="project" onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={[]} current=""
  projects={[]} project="" onProject={noop} onToggle={(id) => opened.push(id)} onCollapse={noop} onDismiss={noop} doingOf={(a) => says[a.id]} />));
const row = (id: string) => host.querySelector<HTMLElement>(`[data-agent-row="laptop/${id}"]`)!;
const text = (id: string, what: string) => row(id).querySelector(what)?.textContent;
const button = () => host.querySelector<HTMLButtonElement>('[data-list-view-menu] button')!;
const menu = () => [...document.querySelectorAll<HTMLButtonElement>('[role^=menuitem]')];
const pick = (label: string) => { act(() => button().click()); act(() => menu().find((x) => x.dataset.label === label)!.click()); };

describe('Card', () => {
  it('says the state, since when, what is asked or done, and all that Classic says', () => {
    render();
    expect(text('ask', '[data-agent-state-words]')).toBe('Needs you5 min');
    expect(text('ask', '[data-agent-doing]')).toBe('wants to change package.json');
    expect(text('work', '[data-agent-doing]')).toBe('Running the tests');
    // t-15741: what it asks the person for may take another line; what it does stays on one.
    const line = (id: string) => row(id).querySelector('[data-agent-doing]')?.className;
    expect(line('ask')).toContain('whitespace-normal');
    expect(line('work')).toContain('truncate');
    for (const id of ['ask', 'work', 'idle']) {
      expect(text(id, '[data-agent-model-line]')).toBe('GPT-5· high');
      expect(text(id, '[data-agent-use-line]')).toBe('12% · 1.2 GB');
    }
    expect(text('work', '[data-agent-name-cell]')).toContain('started by Nova');
    expect(row('work').querySelector('[data-agent-mail]')?.getAttribute('aria-label')).toBe('3 unread');
    expect(row('work').querySelector('[data-no-ask]')).not.toBeNull();
    // An idle agent keeps two lines: its state is in words for a screen reader, its time at the name's end.
    expect(row('idle').querySelector('[data-agent-state-words]')?.className).toContain('sr-only');
    expect(text('idle', '[data-agent-age]')).toBe('5 min');
  });
});

describe('Line', () => {
  it('is the name, what needs you, or the time; the rest is in the tooltip', () => {
    chooseListView('line');
    render();
    expect(row('ask').querySelector('.agent-state-word')?.textContent).toBe('Needs you');
    expect(text('work', '[data-agent-age]')).toBe('5 min');
    expect(row('work').querySelector('[data-agent-facts]')).toBeNull();
    expect(row('work').title).toContain('Running the tests');
    expect(row('work').querySelector('[data-no-ask]')).not.toBeNull();
    expect(text('ask', '[data-agent-state-words]')).toBe('Needs you · 5 min');
    opened = [];
    act(() => row('ask').click());
    expect(opened).toEqual(['laptop/ask']);
  });
});

describe('Detailed', () => {
  const session = { modes: [], models: [], commands: [], config: [], currentMode: '', currentModel: '', contextTokens: 84_000, contextWindow: 100_000 };
  const rich: AgentTileModel[] = [
    { ...fleet[0]!, session, branch: 'main', filesChanged: 3, plan: { done: 2, total: 6 }, resources: { ...resources, history: [100, 200, 120] } },
    { ...fleet[1]!, resources: { ...resources, history: [100, 200, 120] } },
    { ...fleet[2]!, session },
  ];
  const boards = [{ tasks: [{ taskId: 't-30', title: 'Make search faster', status: 'claimed', ownerId: 'laptop/ask' }], leases: [] }] as unknown as BoardModel[];
  const show = (by: 'project' | 'machine' = 'project') => act(() => root.render(<CardBoards.Provider value={boards}><Explorer embedded by={by} onBy={noop} spread={new Map()} fleet={rich} machines={machines} open={[]} current=""
    projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} doingOf={(a) => says[a.id]} /></CardBoards.Provider>));
  const facts = (id: string) => [...row(id).querySelectorAll<HTMLElement>('[data-agent-fact]')].map((x) => [x.dataset.agentFact, x.textContent]);

  it('adds the task, the plan, context and use with their figures, machine, branch and files', () => {
    chooseListView('detail');
    show();
    expect(text('ask', '[data-agent-doing]')).toBe('wants to change package.json');
    expect(facts('ask')).toEqual([['task', 't-30 Make search faster'], ['plan', 'Plan: 2 of 6 steps done'], ['machine', 'Laptop'], ['branch', 'main'], ['files', '3 files changed']]);
    expect([...row('ask').querySelectorAll('.agent-meter')].map((m) => m.textContent)).toEqual(['Context84%', 'CPU12% · 1.2 GB']);
    // Amber is for a context nearly full, never for a busy processor.
    expect([...row('ask').querySelectorAll('.agent-meter [data-warn]')].map((x) => x.textContent)).toEqual(['84%']);
    expect(row('ask').querySelector('.agent-meter__track [data-warn]')).toBeNull();
    // The last readings are drawn for an agent at work; what an agent does not say has no line.
    expect(row('ask').querySelector('[data-cpu-strip]')).toBeNull();
    expect(row('work').querySelector('[data-cpu-strip]')).not.toBeNull();
    expect(facts('work')).toEqual([['machine', 'Laptop']]);
    expect(row('idle').querySelector('.agent-meter')).toBeNull();
    expect(text('idle', '[data-agent-use-line]')).toBe('12% · 1.2 GB');
  });

  it('does not name the machine again under its head, and writes a percent the language\'s way', () => {
    chooseListView('detail');
    setLanguage('tr');
    show('machine');
    expect(facts('ask').map(([what]) => what)).toEqual(['task', 'plan', 'branch', 'files']);
    expect([...row('ask').querySelectorAll('.agent-meter')].map((m) => m.textContent)).toEqual(['Bağlam%84', 'CPU%12 · 1,2 GB']);
    setLanguage('en');
  });

  it('can be only for the agents at work, beside Line', () => {
    chooseListView('line');
    show();
    expect(row('work').dataset.view).toBe('line');
    act(() => button().click());
    const toggle = menu().find((x) => x.dataset.label === 'Working agents in detail')!;
    expect(toggle.getAttribute('role')).toBe('menuitemcheckbox');
    act(() => toggle.click());
    expect([row('ask'), row('work'), row('idle')].map((r) => r.dataset.view)).toEqual(['line', 'detail', 'line']);
    pick('Classic');
    expect(row('work').dataset.view).toBeUndefined();
    act(() => button().click());
    expect(menu().map((x) => x.dataset.label)).not.toContain('Working agents in detail');
  });
});

describe('Tiles', () => {
  it('says the name, the state in words, since when and the context; only a full context\'s figure is amber', () => {
    chooseListView('tiles');
    const session = { modes: [], models: [], commands: [], config: [], currentMode: '', currentModel: '', contextTokens: 91_000, contextWindow: 100_000 };
    act(() => root.render(<Explorer embedded by="project" onBy={noop} spread={new Map()} fleet={fleet.map((a) => ({ ...a, session }))} machines={machines} open={[]} current=""
      projects={[]} project="" onProject={noop} onToggle={(id) => opened.push(id)} onCollapse={noop} onDismiss={noop} doingOf={(a) => says[a.id]} />));
    expect(row('ask').dataset.view).toBe('tiles');
    expect(row('ask').textContent).toContain('Nova');
    expect(row('ask').textContent).toContain('Needs you');
    expect(row('ask').textContent).toContain('91%');
    expect([...row('ask').querySelectorAll('[data-warn]')].map((x) => x.textContent)).toEqual(['91%']);
    expect(row('work').querySelector('[data-no-ask]')).not.toBeNull();
    expect(row('ask').title).toContain('wants to change package.json');
    opened = [];
    act(() => row('idle').click());
    expect(opened).toEqual(['laptop/idle']);
  });
});

describe('Table', () => {
  const many: AgentTileModel[] = [
    { ...fleet[0]!, since: now - 60_000, resources: { ...resources, cpuPermille: 50 } },
    { ...fleet[1]!, since: now - 7_200_000, resources: { ...resources, cpuPermille: 700 } },
    { ...fleet[2]!, since: now - 600_000, resources: undefined },
  ];
  const show = (list = many) => act(() => root.render(<Explorer embedded by="project" onBy={noop} spread={new Map()} fleet={list} machines={machines} open={[]} current=""
    projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} doingOf={(a) => says[a.id]} />));
  const order = () => [...host.querySelectorAll<HTMLElement>('[data-agent-row]')].map((r) => r.dataset.agentRow!.split('/')[1]);
  const head = (by: string) => host.querySelector<HTMLButtonElement>(`[data-sort=${by}]`)!;
  const press = (by: string) => act(() => head(by).click());

  it('is one list with who needs you first, and says the counts once above it', () => {
    chooseListView('table');
    show();
    expect(order()).toEqual(['ask', 'work', 'idle']);
    expect(host.querySelector('[data-group]')).toBeNull();
    expect(host.querySelector('[data-table-sum]')?.firstChild?.textContent).toBe('3 agents');
    expect(host.querySelector('[data-table-sum] [data-group-counts-wide]')?.textContent).toBe('Needs you1Working1');
    expect(host.querySelector('[data-table-sum] [data-group-counts]')?.getAttribute('title')).toContain('1');
    expect(row('work').querySelector('[data-no-ask]')).not.toBeNull();
  });

  it('sorts by a press on a head: highest or newest first with the arrow down, then the other way; none stands last both ways', () => {
    chooseListView('table');
    show();
    const arrow = (by: string) => head(by).querySelector('svg')?.getAttribute('class');
    press('cpu');
    expect(order()).toEqual(['work', 'ask', 'idle']);
    expect(head('cpu').getAttribute('aria-pressed')).toBe('true');
    expect(head('cpu').textContent).toContain('highest or newest first');
    expect(arrow('cpu')).toContain(' rotate-90');
    press('cpu');
    expect(order()).toEqual(['ask', 'work', 'idle']);
    expect(head('cpu').textContent).toContain('lowest or A first');
    expect(arrow('cpu')).toContain('-rotate-90');
    press('time');
    expect(order()).toEqual(['ask', 'idle', 'work']);
    press('agent');
    expect(order()).toEqual(['idle', 'ask', 'work']);
    expect(JSON.parse(localStorage.getItem(LIST_VIEW_KEY)!)).toEqual({ v: 1, view: 'table', sort: 'agent' });
  });

  it('keeps its order while the pointer or the keyboard is in the rows, and is in order again when they leave', () => {
    vi.useFakeTimers();
    try {
      chooseListView('table');
      const busy = (...cpu: number[]) => show(many.slice(0, cpu.length).map((a, i) => ({ ...a, resources: { ...resources, cpuPermille: cpu[i]! } })));
      busy(50, 700);
      if (head('cpu').getAttribute('aria-pressed') !== 'true') press('cpu');
      if (!head('cpu').textContent?.includes('highest')) press('cpu');
      expect(order()).toEqual(['work', 'ask']);
      const over = (type: string, pointerType: string, relatedTarget: Element) => act(() => {
        const e = new MouseEvent(type, { bubbles: true, relatedTarget }); Object.defineProperty(e, 'pointerType', { value: pointerType });
        row('ask').dispatchEvent(e); });
      over('pointerover', 'mouse', document.body);
      busy(900, 700);
      expect(order()).toEqual(['work', 'ask']);
      // One that starts meanwhile stands last.
      busy(900, 700, 990);
      expect(order()).toEqual(['work', 'ask', 'idle']);
      over('pointerout', 'mouse', document.body);
      expect(order()).toEqual(['idle', 'ask', 'work']);
      // A finger's click comes after it has left, so its order stays a moment longer.
      over('pointerover', 'touch', document.body);
      busy(900, 999, 990);
      over('pointerout', 'touch', document.body);
      expect(order()).toEqual(['idle', 'ask', 'work']);
      act(() => vi.advanceTimersByTime(700));
      expect(order()).toEqual(['work', 'idle', 'ask']);
      act(() => row('ask').focus());
      busy(999, 10, 20);
      expect(order()).toEqual(['work', 'idle', 'ask']);
      // A press on a head orders at once.
      press('agent');
      expect(order()).toEqual(['idle', 'ask', 'work']);
      act(() => row('ask').blur());
    } finally { vi.useRealTimers(); }
  });

  it('keeps the menu of a row and its More', () => {
    chooseListView('table');
    show();
    expect(host.querySelector('[data-agent-more="laptop/ask"]')).not.toBeNull();
    expect(row('ask').parentElement!.querySelector('[data-agent-rename]')).not.toBeNull();
  });
});

describe('the View menu', () => {
  it('names the view, changes the list at once and keeps the choice on this device', () => {
    render();
    expect(button().getAttribute('aria-label')).toBe('View: Card');
    act(() => button().click());
    expect(menu().map((x) => [x.dataset.label, x.getAttribute('aria-checked')])).toEqual([['Line', 'false'], ['Card', 'true'], ['Detailed', 'false'], ['Tiles', 'false'], ['Table', 'false'], ['Working agents in detail', 'false'], ['Classic', 'false'], ['Card designs…', null],
      // How the groups' titles look (t-17164).
      ['Off', 'true'], ['Tint', 'false'], ['Card', 'false'], ['Solid', 'false'], ['Line', 'false'], ['Colours and more…', null]]);
    // One of the views and one of the looks is chosen, each by a name of its own.
    expect(menu().filter((x) => x.getAttribute('aria-checked') === 'true').map((x) => [x.getAttribute('role'), x.getAttribute('aria-label') ?? x.dataset.label])).toEqual([['menuitemradio', 'Card'], ['menuitemradio', 'Group titles: Off']]);
    act(() => menu()[0]!.click());
    expect(row('ask').dataset.view).toBe('line');
    expect(button().getAttribute('aria-label')).toBe('View: Line');
    expect(JSON.parse(localStorage.getItem(LIST_VIEW_KEY)!)).toMatchObject({ v: 1, view: 'line' });
    pick('Classic');
    expect(row('ask').dataset.view).toBeUndefined();
    expect(row('ask').querySelector('.agent-state-word')).toBeNull();
  });

  it('draws one agent in the design given to it, inside Card and Detailed, and leaves the list in its view', async () => {
    chooseListView('detail');
    render();
    const give = (targets: Record<string, string>) => act(async () => { const was = readCards(localStorage.getItem('fleet.cardThemes.v1')); expect(await saveCards(was, { ...was, targets }, new Set())).toBeUndefined(); });
    await give({ 'agent/laptop/work': 'console' });
    expect(button().getAttribute('aria-label')).toBe('View: Detailed');
    for (const view of ['Detailed', 'Card']) {
      if (view === 'Card') pick(view);
      expect(row('work').dataset.frame).toBe('ledger');
      expect(row('work').dataset.view).toBeUndefined();
      expect(row('ask').dataset.frame).toBeUndefined();
      expect(row('ask').dataset.view).toBe(view === 'Card' ? 'card' : 'detail');
    }
    // The person's design is not drawn over by the working agents' detail either.
    act(() => chooseWorkingDetail(true));
    expect(row('work').dataset.frame).toBe('ledger');
    pick('Line');
    expect(row('work').dataset.frame).toBeUndefined();
    await give({ 'machine/laptop': 'console' });
    expect(button().getAttribute('aria-label')).toBe('View: Line');
    pick('Card');
    expect(row('idle').dataset.frame).toBe('ledger');
  });

  it('leaves who never chose a view in Card when one agent gets a design', async () => {
    localStorage.clear();
    render();
    act(() => { window.dispatchEvent(new StorageEvent('storage', { key: LIST_VIEW_KEY, newValue: null })); });
    expect(button().getAttribute('aria-label')).toBe('View: Card');
    await act(async () => { const was = readCards(null); expect(await saveCards(was, { ...was, targets: { 'agent/laptop/work': 'console' } }, new Set())).toBeUndefined(); });
    expect(button().getAttribute('aria-label')).toBe('View: Card');
    expect(parseListView(localStorage.getItem(LIST_VIEW_KEY)).view).toBe('card');
    expect(row('work').dataset.frame).toBe('ledger');
  });

  it('shows a design the moment one is chosen, and goes back to it by its name', async () => {
    render();
    await act(async () => { const was = readCards(null); expect(await saveCards(was, { ...was, selected: 'console' }, new Set())).toBeUndefined(); });
    expect(button().getAttribute('aria-label')).toBe('View: Activity log');
    expect(row('ask').dataset.frame).toBe('ledger');
    pick('Card');
    expect(row('ask').dataset.frame).toBeUndefined();
    expect(row('ask').dataset.view).toBe('card');
    pick('Activity log');
    expect(row('ask').dataset.frame).toBe('ledger');
  });
});
