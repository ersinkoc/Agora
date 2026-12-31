// @vitest-environment jsdom
// t-17931: starting a helper preserves its family in every list grouping and look.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { FOLDED_GROUPS_KEY, parseFolded, toggleFolded, unfoldAll } from '../net/foldedGroups';
import { HELPER_FOLDS_KEY, toggleHelperFold, unfoldHelpers } from '../net/helperFolds';
import { chooseListView, chooseWorkingDetail, sortTable, type ListView } from '../net/listView';
import type { GroupBy } from '../net/fleet';
import type { MachineModel } from '../net/view';
import { addProject, removeProject, resetProjectList } from '../net/projectList';
import * as roleSource from './useAgentRole';
import { Explorer } from './Explorer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement;
let root: Root;
const noop = () => {};
const base = { machine: 'Laptop', machineId: 'laptop', workspace: '/w/shop', project: 'shop', projectId: 'p-shop',
  preview: '', accent: 'var(--agent-teal)', kind: 'claude', state: 'idle' } as const;
const starter: AgentTileModel = { ...base, id: 'laptop/starter', name: 'Z Starter' };
const helper: AgentTileModel = { ...base, id: 'laptop/helper', name: 'A Helper', kind: 'codex', state: 'working', parentId: starter.id, parentName: starter.name };
const grandchild: AgentTileModel = { ...helper, id: 'laptop/grandchild', name: 'AA Grandchild', parentId: helper.id, parentName: helper.name };
const other: AgentTileModel = { ...base, id: 'laptop/other', name: 'B Other', state: 'working' };
const machines = [{ id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 4, lastSeenMs: 0 },
  { id: 'desk', name: 'Desk', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }] as MachineModel[];
const groups: GroupBy[] = ['project', 'machine', 'kind', 'state'];
const views: ListView[] = ['line', 'card', 'detail', 'tiles', 'table', 'design'];
beforeEach(() => {
  localStorage.clear(); resetProjectList(); unfoldAll(); unfoldHelpers(); setLanguage('en'); chooseWorkingDetail(false);
  sortTable('state'); sortTable('agent'); // Family cases choose Agent explicitly; the product's default State order remains flat.
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(900);
  host = document.createElement('div'); host.className = 'shell-side'; document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); localStorage.clear(); resetProjectList(); unfoldAll(); unfoldHelpers(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });
const draw = (by: GroupBy, view: ListView, fleet = [helper, other, grandchild, starter], current = '', phone = false, embedded = true) => {
  host.className = phone ? 'phone-agents' : 'shell-side';
  act(() => {
    chooseListView(view);
    root.render(<Explorer embedded={embedded} sheet={phone} by={by} onBy={noop} spread={new Map()} fleet={fleet} machines={machines}
      open={[]} current={current} projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />);
  });
};
const row = (id: string) => host.querySelector<HTMLElement>(`[data-agent-row="${id}"]`);
const ids = () => [...host.querySelectorAll<HTMLElement>('[data-agent-row]')].map(e => e.dataset.agentRow);
const sameGroup = (by: GroupBy, fleet: AgentTileModel[]) => fleet.map(a => by === 'state' ? { ...a, state: 'working' as const } : by === 'kind' ? { ...a, kind: 'claude' } : a);

describe.each(groups)('a helper family grouped by %s', by => {
  it.each(views)('keeps starter, helper and grandchild together and indented in %s', view => {
    draw(by, view, sameGroup(by, [helper, other, grandchild, starter]));
    if (view === 'tiles') expect(Number(host.querySelector('[data-columns]')?.getAttribute('data-columns'))).toBeGreaterThan(1);
    const order = ids(), at = order.indexOf(starter.id);
    expect(order.slice(at, at + 3)).toEqual([starter.id, helper.id, grandchild.id]);
    expect(row(helper.id)?.closest('li')?.dataset.helper).toBe('1');
    expect(row(grandchild.id)?.closest('li')?.dataset.helper).toBe('2');
    expect(new Set(order).size).toBe(order.length);
  });
});

it.each([false, true])('keeps a leader and its family in name order in the Agent column (descending=%s)', descending => {
  vi.spyOn(roleSource, 'useAgentRoles').mockReturnValue(new Map([[starter.id, { role: 'leader' as const }]]));
  draw('project', 'table');
  if (descending) act(() => sortTable('agent'));
  const order = ids(), at = order.indexOf(starter.id);
  expect(order.slice(at, at + 3)).toEqual([starter.id, helper.id, grandchild.id]);
  expect(order.indexOf(other.id) < at).toBe(!descending);
});

it('joins a helper across machines by project but leaves it on its own machine by machine', () => {
  const away: AgentTileModel = { ...helper, id: 'desk/helper', machine: 'Desk', machineId: 'desk', workspace: '/another/shop' };
  draw('project', 'card', [away, starter]);
  expect(ids()).toEqual([starter.id, away.id]);
  expect(row(away.id)?.closest('li')?.dataset.helper).toBe('1');
  draw('machine', 'card', [away, starter]);
  expect(row(away.id)?.closest('[data-machine-id]')?.getAttribute('data-machine-id')).toBe('desk');
  expect(row(away.id)?.closest('li')?.dataset.helper).toBeUndefined();
  expect(row(away.id)?.closest('li')?.textContent).toContain('started by Z Starter');
});

it('keeps a helper in its own folder on the same machine and names its starter', () => {
  const elsewhere = { ...helper, project: undefined, projectId: undefined, workspace: '/other/folder' };
  draw('machine', 'card', [elsewhere, starter]);
  expect(new Set(ids())).toEqual(new Set([starter.id, elsewhere.id]));
  expect(row(elsewhere.id)?.closest('li')?.dataset.helper).toBeUndefined();
  expect(row(elsewhere.id)?.closest('li')?.textContent).toContain('started by Z Starter');
  const folder = row(elsewhere.id)!.closest('ul')!.parentElement!.querySelector('[data-tree-folder]');
  expect(folder?.getAttribute('data-tree-folder')).toBe('/other/folder');
});

it('keeps a helper that needs the person in Needs you, with its own starter named', () => {
  const waiting = { ...helper, state: 'needs-you' as const };
  draw('state', 'card', [waiting, starter]);
  expect(row(waiting.id)?.closest('[data-group]')?.getAttribute('data-group')).toBe('needs-you');
  expect(row(waiting.id)?.closest('li')?.dataset.helper).toBeUndefined();
  expect(row(waiting.id)?.closest('li')?.textContent).toContain('started by Z Starter');
  expect(ids().filter(id => id === waiting.id)).toHaveLength(1);
});

it('leaves a filtered middle agent’s child at top level naming its own starter', () => {
  draw('project', 'card', [starter, grandchild]);
  expect(row(grandchild.id)?.closest('li')?.dataset.helper).toBeUndefined();
  expect(row(grandchild.id)?.closest('li')?.textContent).toContain('started by A Helper');
});

it.each(['project', 'machine', 'kind', 'state'] as const)('folds a starter in %s without hiding a waiting grandchild or losing the hidden count', by => {
  const [member, parent] = sameGroup(by, [helper, starter]);
  const waiting = { ...grandchild, ...(by === 'kind' ? { kind: 'claude' } : {}), state: 'needs-you' as const };
  draw(by, 'card', [member!, waiting, parent!]);
  const fold = host.querySelector<HTMLButtonElement>(`[data-helper-toggle="${starter.id}"]`);
  expect(fold).not.toBeNull();
  expect(fold?.getAttribute('aria-label')).toContain('Hide one helper');
  act(() => fold?.click());
  expect(row(helper.id)).toBeNull();
  expect(row(waiting.id)).not.toBeNull();
  expect(fold?.textContent).toContain('1');
  expect(fold?.getAttribute('aria-expanded')).toBe('false');
  expect(fold?.getAttribute('aria-label')).toContain('Show one helper');
});

it('keeps focus when a waiting helper goes back under its starter', () => {
  draw('state', 'card', [{ ...helper, state: 'needs-you' }, { ...starter, state: 'working' }]);
  act(() => row(helper.id)?.focus());
  expect(document.activeElement).toBe(row(helper.id));
  draw('state', 'card', [helper, { ...starter, state: 'working' }]);
  expect(document.activeElement).toBe(row(helper.id));
  expect(ids()).toEqual([starter.id, helper.id]);
});

it('keeps an opened helper back when it leaves Needs you', () => {
  draw('state', 'card', [{ ...helper, state: 'needs-you' }, { ...starter, state: 'working' }]);
  act(() => host.querySelector<HTMLButtonElement>(`[data-agent-more="${helper.id}"]`)?.click());
  expect(document.getElementById(`agent-back-list-${helper.id}`)).not.toBeNull();
  act(() => document.getElementById(`agent-back-list-${helper.id}`)?.querySelector<HTMLButtonElement>('[data-agent-less]')?.focus());
  draw('state', 'card', [helper, { ...starter, state: 'working' }]);
  expect(document.getElementById(`agent-back-list-${helper.id}`)).not.toBeNull();
  expect((document.activeElement as HTMLElement)?.dataset.agentLess).toBe(helper.id);
});

it('counts assigned members once and keeps real state counts while a family is folded', () => {
  draw('state', 'card', [helper, other, { ...starter, state: 'working' }]);
  const group = row(starter.id)?.closest('[data-group]');
  expect(group?.getAttribute('data-group')).toBe('working');
  expect(group?.querySelector('[data-group-counts]')?.getAttribute('title')).toBe('3 agents · 3 working');
  act(() => group?.querySelector<HTMLButtonElement>('[data-helper-toggle]')?.click());
  expect(group?.querySelector('[data-group-counts]')?.getAttribute('title')).toBe('3 agents · 3 working');
  expect(ids()).toHaveLength(2);
});

it.each([false, true])('leaves a helper of an ended or interrupted starter at the top level (interrupted=%s)', interrupted => {
  const ended = { ...starter, closed: true, endedMs: Date.now(), ...(interrupted ? { interrupted: { resumable: true, stillRunning: false } } : {}) };
  draw('project', 'card', [helper, ended]);
  expect(row(helper.id)?.closest('li')?.dataset.helper).toBeUndefined();
  expect(row(helper.id)?.closest('li')?.textContent).toContain('started by Z Starter');
});

it('puts focus on the starter toggle when the focused helper is folded away', () => {
  draw('project', 'card', [helper, starter]);
  act(() => row(helper.id)?.focus());
  const toggle = host.querySelector<HTMLButtonElement>(`[data-helper-toggle="${starter.id}"]`);
  act(() => toggle?.click());
  expect(row(helper.id)).toBeNull();
  expect(document.activeElement).toBe(toggle);
});

it.each(['card', 'tiles'] as const)('keeps the starter with a selected helper across a window boundary in %s', view => {
  vi.stubGlobal('IntersectionObserver', class { observe() {} disconnect() {} });
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  const many: AgentTileModel[] = Array.from({ length: 140 }, (_, i) => ({ ...base, id: `laptop/ordinary-${i}`, name: `Ordinary ${i}` }));
  many.splice(11, 0, starter, helper, grandchild);
  draw('machine', view, many, helper.id);
  expect(row(helper.id)).not.toBeNull();
  expect(row(starter.id)).not.toBeNull();
  expect(row(helper.id)?.closest('li')?.dataset.helper).toBe('1');
  expect(ids().length).toBeLessThan(80);
});

it.each(groups)('keeps a helper tree on the phone grouped by %s', by => {
  draw(by, 'card', sameGroup(by, [helper, starter]), '', true);
  expect(ids()).toEqual([starter.id, helper.id]);
  expect(row(helper.id)?.closest('li')?.dataset.helper).toBe('1');
});

it('keeps a helper in its pinned project with its row and controls', () => {
  addProject('p-tools', 'Tools', { node: 'laptop', path: '/w/tools' }, true);
  const elsewhere = { ...helper, project: 'tools', projectId: 'p-tools', workspace: '/w/tools' };
  draw('project', 'card', [elsewhere, starter]);
  const kept = host.querySelector<HTMLButtonElement>('[data-project-row="p-tools"]');
  expect(kept).not.toBeNull();
  expect(kept?.closest('section')?.querySelector('[data-agent-row]')).toBe(row(helper.id));
  expect(row(helper.id)?.closest('section')?.querySelector('[data-project-row]')?.getAttribute('data-project-row')).toBe('p-tools');
});

it.each(['p-shop', 'p-tools'])('keeps the person’s removed-project boundary (%s)', removed => {
  removeProject(removed);
  const elsewhere = { ...helper, project: 'tools', projectId: 'p-tools', workspace: '/w/tools' };
  draw('project', 'card', [elsewhere, starter]);
  expect(row(helper.id)?.closest('li')?.dataset.helper).toBeUndefined();
  expect(row(helper.id)?.closest('li')?.textContent).toContain('started by Z Starter');
  expect(!!row(helper.id)?.closest('[data-sidebar-other]')).toBe(removed === 'p-tools');
  expect(!!row(starter.id)?.closest('[data-sidebar-other]')).toBe(removed === 'p-shop');
});

const search = (value: string) => {
  const input = host.querySelector<HTMLInputElement>('input')!;
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!;
  act(() => { setter.call(input, value); input.dispatchEvent(new Event('input', { bubbles: true })); });
};

it('shows only a matched helper as an orphan, rather than pulling a filtered starter back in', () => {
  draw('project', 'card', [helper, starter]); search('A Helper');
  expect(ids()).toEqual([helper.id]);
  expect(row(helper.id)?.closest('li')?.dataset.helper).toBeUndefined();
  expect(row(helper.id)?.closest('li')?.textContent).toContain('started by Z Starter');
});

it('keeps the whole family when a search matches the person’s project name', () => {
  addProject('p-shop', 'Storefront', { node: 'laptop', path: '/w/shop' });
  draw('project', 'card', [helper, starter]); search('Storefront');
  expect(ids()).toEqual([starter.id, helper.id]);
  expect(row(helper.id)?.closest('li')?.dataset.helper).toBe('1');
});

it.each(groups)('keeps a helper that is a leader under its own starter in %s', by => {
  vi.spyOn(roleSource, 'useAgentRoles').mockReturnValue(new Map([[helper.id, { role: 'leader' as const }]]));
  draw(by, 'card', sameGroup(by, [other, helper, starter]));
  const order = ids(), at = order.indexOf(starter.id);
  expect(order.slice(at, at + 2)).toEqual([starter.id, helper.id]);
});

it('sorts CPU strictly in both directions and shows every helper even when its family is folded', () => {
  const cpu = (value: number) => ({ cpuPermille: value, memoryBytes: 1024, memoryPeakBytes: 1024, processes: 1, outliving: 0, children: [], atMs: Date.now() }) as unknown as AgentTileModel['resources'];
  draw('project', 'table', [{ ...helper, resources: cpu(700) }, { ...other, resources: cpu(500) }, { ...starter, resources: cpu(50) }]);
  act(() => host.querySelector<HTMLButtonElement>(`[data-helper-toggle="${starter.id}"]`)!.click());
  expect(row(helper.id)).toBeNull();
  act(() => sortTable('cpu'));
  expect(ids()).toEqual([helper.id, other.id, starter.id]);
  expect(host.querySelector('[data-helper], [data-helper-toggle], [data-helper-summary], .helper-stem, .helper-continuation')).toBeNull();
  expect(row(helper.id)?.closest('li')?.textContent).toContain('started by Z Starter');
  act(() => sortTable('cpu'));
  expect(ids()).toEqual([starter.id, other.id, helper.id]);
  act(() => sortTable('agent'));
  expect(row(helper.id)).toBeNull();
  expect(host.querySelector(`[data-helper-toggle="${starter.id}"]`)?.getAttribute('aria-expanded')).toBe('false');
});

it('keeps the family folded by starter identity while the starter changes state', () => {
  draw('state', 'card', [{ ...helper, state: 'idle' }, starter]);
  act(() => host.querySelector<HTMLButtonElement>(`[data-helper-toggle="${starter.id}"]`)?.click());
  draw('state', 'card', [{ ...helper, state: 'idle' }, { ...starter, state: 'working' }]);
  expect(row(helper.id)?.closest('[data-group]')?.getAttribute('data-group')).toBe('idle');
  expect(row(helper.id)).not.toBeNull();
  draw('state', 'card', [helper, { ...starter, state: 'working' }]);
  const fold = host.querySelector<HTMLButtonElement>(`[data-helper-toggle="${starter.id}"]`);
  expect(fold?.getAttribute('aria-expanded')).toBe('false');
  expect(row(helper.id)).toBeNull();
  expect(row(starter.id)?.closest('[data-group]')?.getAttribute('data-group')).toBe('working');
});

it('holds the table target when a new helper arrives, then joins it after the pointer leaves', () => {
  vi.useFakeTimers();
  try {
    const first = { ...starter, name: '0 Starter' };
    draw('project', 'table', [first, other]);
    act(() => { sortTable('state'); sortTable('agent'); });
    const before = ids();
    expect(before).toEqual([starter.id, other.id]);
    const table = row(starter.id)!.closest('ul')!.parentElement!;
    act(() => table.dispatchEvent(new MouseEvent('pointerover', { bubbles: true })));
    draw('project', 'table', [first, other, helper]);
    expect(ids()).toEqual([...before, helper.id]);
    expect(row(helper.id)?.closest('li')?.dataset.helper).toBeUndefined();
    act(() => { table.dispatchEvent(new MouseEvent('pointerout', { bubbles: true, relatedTarget: document.body })); vi.advanceTimersByTime(601); });
    const order = ids(), at = order.indexOf(starter.id);
    expect(order.slice(at, at + 2)).toEqual([starter.id, helper.id]);
  } finally { vi.useRealTimers(); }
});

it('keeps the phone close control focused while its helper rejoins the starter', () => {
  draw('state', 'card', [{ ...helper, state: 'needs-you' }, { ...starter, state: 'working' }], '', true);
  act(() => host.querySelector<HTMLButtonElement>(`[data-agent-more="${helper.id}"]`)?.click());
  const close = document.querySelector<HTMLButtonElement>(`[data-agent-sheet] [data-agent-less="${helper.id}"]`);
  expect(close).not.toBeNull();
  act(() => close!.focus());
  draw('state', 'card', [helper, { ...starter, state: 'working' }], '', true);
  expect(document.activeElement).toBe(close);
  expect(close!.isConnected).toBe(true);
  act(() => close!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
  expect(document.querySelector('[data-agent-sheet]')).toBeNull();
});

it('keeps an unfinished rename and its selection when the helper changes groups', () => {
  draw('state', 'card', [{ ...helper, state: 'needs-you' }, { ...starter, state: 'working' }]);
  act(() => host.querySelector<HTMLButtonElement>(`[data-agent-rename="${helper.id}"]`)?.click());
  const input = host.querySelector<HTMLInputElement>('[data-agent-naming] input')!;
  act(() => { input.focus(); input.value = 'New name pending'; input.setSelectionRange(3, 6); });
  draw('state', 'card', [helper, { ...starter, state: 'working' }]);
  const moved = host.querySelector<HTMLInputElement>('[data-agent-naming] input')!;
  expect(document.activeElement).toBe(moved);
  expect(moved.value).toBe('New name pending');
  expect([moved.selectionStart, moved.selectionEnd]).toEqual([3, 6]);
});

it.each(['project', 'machine', 'kind'] as const)('lifts an idle starter with a waiting helper above ordinary work in %s', by => {
  draw(by, 'card', [other, starter, { ...helper, ...(by === 'kind' ? { kind: 'claude' } : {}), state: 'needs-you' }]);
  const order = ids();
  expect(order.indexOf(starter.id)).toBeLessThan(order.indexOf(other.id));
  expect(order.slice(0, 2)).toEqual([starter.id, helper.id]);
});

it('keeps nonwaiting children out of Needs you when their starter needs the person', () => {
  draw('state', 'card', [{ ...starter, state: 'needs-you' }, helper, grandchild]);
  const needs = row(starter.id)!.closest('[data-group]')!;
  expect([...needs.querySelectorAll<HTMLElement>('[data-agent-row]')].map(e => e.dataset.agentRow)).toEqual([starter.id]);
  expect(row(helper.id)?.closest('[data-group]')?.getAttribute('data-group')).toBe('working');
  expect(row(helper.id)?.closest('li')?.textContent).toContain('started by Z Starter');
});

it('caps drawn indentation while keeping the true accessible depth of a long family', () => {
  const chain = Array.from({ length: 14 }, (_, i) => ({ ...base, id: `laptop/deep-${i}`, name: `Deep ${i}`,
    ...(i ? { parentId: `laptop/deep-${i - 1}`, parentName: `Deep ${i - 1}` } : {}) }));
  draw('project', 'card', chain);
  const last = row(chain.at(-1)!.id)!.closest('li')!;
  expect(last.dataset.helper).toBe('3');
  expect(last.getAttribute('aria-level')).toBe('14');
  expect(ids()).toEqual(chain.map(a => a.id));
});

it('closes a hidden helper back instead of reopening it when the family unfolds', () => {
  draw('project', 'card', [starter, helper]);
  act(() => host.querySelector<HTMLButtonElement>(`[data-agent-more="${helper.id}"]`)!.click());
  const fold = host.querySelector<HTMLButtonElement>('[data-helper-toggle]')!;
  act(() => fold.click());
  expect(document.querySelector('[data-agent-back]')).toBeNull();
  act(() => fold.click());
  expect(row(helper.id)).not.toBeNull();
  expect(document.querySelector('[data-agent-back]')).toBeNull();
});

it('reverses the flat table state sort without family decoration', () => {
  act(() => { sortTable('agent'); sortTable('state'); });
  draw('project', 'table', [starter, helper, { ...other, state: 'needs-you' }]);
  expect(ids()).toEqual([other.id, helper.id, starter.id]);
  expect(host.querySelector('[data-helper], [data-helper-toggle], .helper-stem')).toBeNull();
  act(() => sortTable('state'));
  expect(ids()).toEqual([starter.id, helper.id, other.id]);
});

it('keeps the old frame Needs you order flat, including a helper and a leader', () => {
  vi.spyOn(roleSource, 'useAgentRoles').mockReturnValue(new Map([[helper.id, { role: 'leader' as const }]]));
  draw('project', 'card', [starter, other, helper].map(a => ({ ...a, state: 'needs-you' })), '', false, false);
  const waiting = [...host.querySelectorAll<HTMLElement>('[data-needs-you] [data-agent-row]')];
  expect(waiting.map(e => e.dataset.agentRow)).toEqual([starter.id, other.id, helper.id]);
  expect(waiting.every(e => !e.closest('li')!.dataset.helper)).toBe(true);
});

it('keeps the row and its controls for an unkept project without moving its helper elsewhere', () => {
  draw('project', 'card', [{ ...helper, project: 'tools', projectId: 'p-tools', workspace: '/w/tools' }, starter]);
  const project = host.querySelector('[data-project-row="p-tools"]');
  expect(project).not.toBeNull();
  expect(project!.closest('section')!.querySelector('[data-project-empty]')).toBeNull();
  expect(row(helper.id)!.closest('section')!.querySelector('[data-project-row]')!.getAttribute('data-project-row')).toBe('p-tools');
});

it('keeps ordinary Other agents in their original order while joining helpers', () => {
  removeProject('p-shop');
  vi.spyOn(roleSource, 'useAgentRoles').mockReturnValue(new Map([[helper.id, { role: 'leader' as const }]]));
  draw('project', 'card', [{ ...other, state: 'idle' }, starter, helper]);
  expect(ids()).toEqual([other.id, starter.id, helper.id]);
});

it('does not evict project folds after many short-lived helper families', () => {
  toggleFolded('~project:p-shop');
  for (let i = 0; i < 300; i++) toggleHelperFold(`~helper:laptop/temporary-${i}`);
  expect(parseFolded(localStorage.getItem(FOLDED_GROUPS_KEY))).toEqual(['~project:p-shop']);
  expect(parseFolded(localStorage.getItem(HELPER_FOLDS_KEY))).toHaveLength(256);
});

it('keeps machine folder headings in their original order when a later folder needs the person', () => {
  draw('machine', 'card', [starter, { ...other, projectId: 'p-later', project: 'later', workspace: '/w/later', state: 'needs-you' }]);
  const folders = [...host.querySelectorAll<HTMLElement>('[data-machine-id="laptop"] [data-tree-folder]')];
  expect(folders.map(e => e.textContent?.includes('shop'))).toEqual([true, false]);
});

it('keeps each kind heading and its original order when a helper has a different kind', () => {
  const ordinary = { ...other, kind: 'gemini', state: 'needs-you' as const };
  draw('kind', 'card', [ordinary, starter, { ...helper, state: 'needs-you' }]);
  expect([...host.querySelectorAll<HTMLElement>('[data-group]')].map(e => e.dataset.group)).toEqual(['codex', 'gemini', 'claude']);
});

it('names the true starter again after the drawn indentation stops', () => {
  const chain = Array.from({ length: 5 }, (_, i) => ({ ...base, id: `laptop/generation-${i}`, name: `Generation ${i}`,
    ...(i ? { parentId: `laptop/generation-${i - 1}`, parentName: `Generation ${i - 1}` } : {}) }));
  draw('project', 'card', chain);
  expect(row(chain[3]!.id)!.closest('li')!.dataset.helperDeep).toBeUndefined();
  const last = row(chain[4]!.id)!;
  expect(last.closest('li')!.dataset.helperDeep).toBe('true');
  expect(last.querySelector('[data-agent-parent]')!.textContent).toContain('started by Generation 3');
  expect(last.querySelector('[data-helper-started-by]')).toBeNull();
  expect(last.title).toContain('started by Generation 3');
});

it('shows all helpers and the waiting count in a fold row below the starter', () => {
  draw('project', 'card', [starter, helper, { ...grandchild, state: 'needs-you' }]);
  const entry = row(starter.id)!.closest('li')!;
  const toggle = entry.querySelector<HTMLButtonElement>('[data-helper-toggle]')!;
  expect(toggle.textContent).toContain('2 helpers');
  expect(toggle.textContent).not.toContain('1 needs you');
  expect(toggle.previousElementSibling).toBe(row(starter.id)!.parentElement);
  act(() => toggle.click());
  expect(row(helper.id)).toBeNull();
  expect(row(grandchild.id)).not.toBeNull();
  expect(toggle.textContent).toContain('2 helpers');
  expect(toggle.textContent).toContain('1 needs you');
});

it('keeps an ordinary tile back full width when no helper family is in the list', () => {
  draw('project', 'tiles', [starter, other]);
  act(() => host.querySelector<HTMLButtonElement>(`[data-agent-more="${other.id}"]`)!.click());
  const back = host.querySelector('[data-agent-back]')!;
  expect(back).not.toBeNull();
  expect(back.closest('li')!.style.gridColumn).toBe('1 / -1');
});

it('keeps one fold row at the family root and ignores an older inner fold preference', () => {
  toggleHelperFold(`~helper:${helper.id}`);
  draw('project', 'card', [starter, helper, grandchild]);
  expect(row(grandchild.id)).not.toBeNull();
  expect(host.querySelectorAll('[data-helper-toggle]')).toHaveLength(1);
  expect(host.querySelector('[data-helper-toggle]')?.getAttribute('data-helper-toggle')).toBe(starter.id);
  expect(host.querySelector(`[data-helper-summary="${helper.id}"]`)).toBeNull();
});

it('gives a waiting grandchild no dead fold control when its starter is hidden', () => {
  const waiting = { ...grandchild, state: 'needs-you' as const };
  const last = { ...helper, id: 'laptop/fourth', name: 'Fourth', parentId: waiting.id, parentName: waiting.name };
  draw('project', 'card', [starter, helper, waiting, last]);
  act(() => host.querySelector<HTMLButtonElement>(`[data-helper-toggle="${starter.id}"]`)!.click());
  expect(row(helper.id)).toBeNull();
  expect(row(last.id)).toBeNull();
  const entry = row(waiting.id)!.closest('li')!;
  expect(entry.dataset.helper).toBeUndefined();
  expect(entry.querySelector('[data-helper-toggle], [data-helper-summary]')).toBeNull();
  expect(host.querySelectorAll('[data-helper-toggle]')).toHaveLength(1);
});
