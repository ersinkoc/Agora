// @vitest-environment jsdom
// t-15603: the Agents list's views. What Classic says is still said by Card, a view is chosen in the list, and a chosen design is never lost.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { AgentResourcesV } from '../net/agentResources';
import { chooseListView, LIST_VIEW_KEY } from '../net/listView';
import type { MachineModel } from '../net/view';
import { readCards, saveCards } from './cardLayouts';
import { Explorer } from './Explorer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { localStorage.clear(); setLanguage('en'); chooseListView('card'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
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

describe('the View menu', () => {
  it('names the view, changes the list at once and keeps the choice on this device', () => {
    render();
    expect(button().getAttribute('aria-label')).toBe('View: Card');
    act(() => button().click());
    expect(menu().map((x) => [x.dataset.label, x.getAttribute('aria-checked')])).toEqual([['Line', 'false'], ['Card', 'true'], ['Classic', 'false'], ['Card designs…', null]]);
    act(() => menu()[0]!.click());
    expect(row('ask').dataset.view).toBe('line');
    expect(button().getAttribute('aria-label')).toBe('View: Line');
    expect(JSON.parse(localStorage.getItem(LIST_VIEW_KEY)!)).toEqual({ v: 1, view: 'line' });
    pick('Classic');
    expect(row('ask').dataset.view).toBeUndefined();
    expect(row('ask').querySelector('.agent-state-word')).toBeNull();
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
