// @vitest-environment jsdom
// t-15521: the heads of the Agents list's groups as cards: none until chosen, then every grouping's groups carry the look and a colour.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { chooseGroupLook, chooseTitleLook, GROUP_TITLES_KEY } from '../net/groupTitles';
import { chooseListView } from '../net/listView';
import type { MachineModel } from '../net/view';
import { ColourDialogHost } from './ColourChoice';
import { Explorer } from './Explorer';
import GroupTitles from './GroupTitles';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };
const base = { machine: 'Laptop', machineId: 'laptop', workspace: '/w/shop', project: 'shop', projectId: 'id:shop', preview: '', accent: 'var(--agent-teal)' };
const fleet: AgentTileModel[] = [
  { ...base, id: 'laptop/a1', name: 'claude · amber', kind: 'claude', state: 'needs-you' },
  { ...base, id: 'laptop/a2', name: 'codex · teal', kind: 'codex', state: 'working' },
  { ...base, id: 'laptop/a3', name: 'build', state: 'finished', projectId: undefined, project: undefined, workspace: '' },
];
const machines = [{ id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: Date.now() }] as MachineModel[];
const noop = () => {};
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => { root.unmount(); chooseTitleLook('classic'); chooseGroupLook('state', undefined); }); host.remove(); });
const list = (by: 'machine' | 'project' | 'kind' | 'state') => act(() => root.render(<Explorer embedded by={by} onBy={noop} spread={new Map()} fleet={fleet}
  machines={machines} open={[]} projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
const looks = () => [...host.querySelectorAll<HTMLElement>('section:is([data-group], [data-machine-id])')]
  .map(s => [s.dataset.titleLook, s.style.getPropertyValue('--group-colour')]);

it('leaves every head as it is until a look is chosen', () => {
  for (const by of ['machine', 'project', 'kind', 'state'] as const) {
    list(by);
    expect(looks().length).toBeGreaterThan(0);
    // Each head has its mark in the group's colour (t-15767); a project's is its folder.
    expect(looks().every(([look, colour]) => !look && !!colour), by).toBe(true);
    expect(host.querySelectorAll('[data-title-mark]').length).toBe(by === 'project' ? 0 : looks().length);
  }
});

it('draws every grouping in the chosen look, each group in its colour', () => {
  act(() => { chooseTitleLook('tint'); chooseGroupLook('state', 'solid'); });
  for (const by of ['machine', 'project', 'kind'] as const) {
    list(by);
    const drawn = looks();
    expect(drawn.every(([look]) => look === 'tint'), by).toBe(true);
    // One project alone has a colour too; what has no project or kind is grey.
    expect(drawn.every(([, colour]) => /^var\(--(agent-(teal|violet|sky|mint)|text-muted)\)$/.test(colour ?? '')), JSON.stringify(drawn)).toBe(true);
    expect(drawn.some(([, colour]) => colour?.startsWith('var(--agent-')), by).toBe(true);
    expect(host.querySelectorAll('[data-title-mark]').length).toBe(drawn.length);
  }
  list('state');
  expect(looks()).toEqual([['solid', 'var(--state-needs-you)'], ['solid', 'var(--state-working)'], ['solid', 'var(--state-finished)']]);
});

it('the dialog chooses a look for all, one for a grouping and a kind\'s colour, and keeps them on this device', () => {
  act(() => root.render(<GroupTitles agents={fleet} close={noop} />));
  const $ = <T extends Element>(css: string) => document.querySelector<T>(`[data-group-titles] ${css}`)!;
  expect($('[data-title-choice=classic]').getAttribute('aria-pressed')).toBe('true');
  expect($('[data-kind-colour]')).toBeNull();
  act(() => $<HTMLButtonElement>('[data-title-choice=card]').click());
  act(() => $<HTMLButtonElement>('[data-kind-colour=codex] [data-colour=mint]').click());
  const state = $<HTMLSelectElement>('[data-title-group=state]');
  act(() => { state.value = 'line'; state.dispatchEvent(new Event('change', { bubbles: true })); });
  expect(JSON.parse(localStorage.getItem(GROUP_TITLES_KEY)!)).toEqual({ v: 1, all: 'card', byGroup: { state: 'line' }, kindColours: { codex: 'mint' }, stateColours: {} });
  act(() => { state.value = ''; state.dispatchEvent(new Event('change', { bubbles: true })); });
  expect(JSON.parse(localStorage.getItem(GROUP_TITLES_KEY)!).byGroup).toEqual({});
});

it('is chosen in the list\'s View menu, with Off, for what the list shows; a table has no titles (t-17164)', () => {
  const pick = (name: string, last = false) => {
    act(() => host.querySelector<HTMLButtonElement>('[data-list-view-menu] button')!.click());
    const rows = [...document.querySelectorAll<HTMLButtonElement>(`[role=menu] [data-label="${name}"]`)];
    act(() => rows.at(last ? -1 : 0)!.click());
  };
  const shown = () => host.querySelector<HTMLElement>('.ide-group')!.dataset.titleLook;
  const kept = () => JSON.parse(localStorage.getItem(GROUP_TITLES_KEY)!);
  list('project');
  pick('Card', true);
  expect(shown()).toBe('card');
  // A grouping with a look of its own takes the choice, so what is chosen always shows; the others stay.
  act(() => chooseGroupLook('project', 'line'));
  pick('Solid');
  expect([shown(), kept().all, kept().byGroup]).toEqual(['solid', 'card', { project: 'solid' }]);
  pick('Off');
  expect([shown(), kept().all, kept().byGroup]).toEqual([undefined, 'card', { project: 'classic' }]);
  act(() => { chooseGroupLook('project', undefined); chooseListView('table'); });
  act(() => host.querySelector<HTMLButtonElement>('[data-list-view-menu] button')!.click());
  const labels = [...document.querySelectorAll<HTMLElement>('[role=menu] [data-label]')].map((x) => x.dataset.label);
  expect(labels).not.toContain('Tint');
  expect(labels).toContain('Colours and more…');
  act(() => chooseListView('card'));
});

it('closes only the colour window on Escape, and the keyboard is back on the swatch that asked (t-17164)', async () => {
  act(() => { chooseTitleLook('card'); root.render(<><GroupTitles agents={fleet} close={noop} /><ColourDialogHost /></>); });
  const swatch = document.querySelector<HTMLButtonElement>('[data-state-colour=working] [data-colour=custom]')!;
  await act(async () => { await import('./ColourDialog'); swatch.focus(); swatch.click(); });
  await act(async () => {});
  expect(document.querySelector('[data-colour-dialog]')!.contains(document.activeElement)).toBe(true);
  await act(async () => { document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })); });
  await act(async () => { await new Promise((r) => setTimeout(r, 0)); });
  expect(document.querySelector('[data-colour-dialog]')).toBeNull();
  expect(document.querySelector('[data-group-titles]')).not.toBeNull();
  expect(document.activeElement).toBe(swatch);
});

it('takes any colour for a kind and a state, keeps the solid head readable, and goes back to the automatic one', async () => {
  act(() => { chooseTitleLook('solid'); root.render(<><GroupTitles agents={fleet} close={noop} /><ColourDialogHost /></>); });
  const $ = <T extends Element>(css: string) => document.querySelector<T>(css)!;
  const type = (text: string) => {
    const field = $<HTMLInputElement>('[data-colour-dialog] input:not([type=color])');
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field, text);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  };
  const use = () => $<HTMLButtonElement>('[data-colour-dialog] button[type=submit]');
  for (const [row, field, key] of [['state', 'stateColours', 'working'], ['kind', 'kindColours', 'claude']] as const) {
    const at = `[data-${row}-colour=${key}]`;
    expect($(`${at} [data-colour=auto]`)).toBeNull();
    await act(async () => { await import('./ColourDialog'); $<HTMLButtonElement>(`${at} [data-colour=custom]`).click(); });
    await act(async () => {});
    expect(use().disabled).toBe(true);
    act(() => type('#ff'));
    expect(use().disabled).toBe(true);
    act(() => type('FFFF00'));
    act(() => use().click());
    expect(document.querySelector('[data-colour-dialog]')).toBeNull();
    expect(JSON.parse(localStorage.getItem(GROUP_TITLES_KEY)!)[field][key]).toBe('#ffff00');
    expect($(`${at} [data-colour=custom]`).getAttribute('aria-checked')).toBe('true');
  }
  list('state');
  const head = host.querySelector<HTMLElement>('[data-group=working]')!;
  expect(head.style.getPropertyValue('--group-colour')).toBe('#ffff00');
  expect(head.style.getPropertyValue('--group-ink')).toBe('#000000');
  act(() => root.render(<GroupTitles agents={fleet} close={noop} />));
  for (const at of ['[data-state-colour=working]', '[data-kind-colour=claude]']) act(() => $<HTMLButtonElement>(`${at} [data-colour=auto]`).click());
  expect(localStorage.getItem(GROUP_TITLES_KEY)).not.toMatch(/working|claude/);
});
