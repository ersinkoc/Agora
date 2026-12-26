// @vitest-environment jsdom
// ADR-0113 amendment (t-571): a project's colour is on its folder icon wherever the project is named (the Agents list's folder rows and
// Project headings), only with two projects or more; the frame line stays the machine's. It is changed in one place: the menu on a
// Project heading (its ⋯ menu's Colour entry). A choice is kept on this device.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import type { GroupBy } from '../net/fleet';
import { assignProjectColours, PROJECT_COLOURS_KEY } from '../net/projectColour';
import { Explorer } from './Explorer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); localStorage.clear(); });

const agent = (id: string, project: string, projectId: string): AgentTileModel =>
  ({ id: `laptop/${id}`, name: id, kind: 'claude', accent: 'var(--agent-amber)', state: 'idle', machine: 'Laptop', machineId: 'laptop', workspace: project, project, projectId, preview: '' });
const machines = [{ id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: Date.now() }] as MachineModel[];
const noop = () => {};
const render = (by: GroupBy, fleet: AgentTileModel[]) => act(() => root.render(
  <Explorer by={by} onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={[]} projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
const two = [agent('a1', 'alpha', 'id:alpha'), agent('a2', 'beta', 'id:beta')];
const headingColour = (projectId: string) => host.querySelector(`[data-group="${projectId}"] [data-project-colour]`)?.getAttribute('data-project-colour');

describe('a project\'s colour', () => {
  it('marks each Project heading\'s folder, as assigned over the projects the window knows', () => {
    render('project', two);
    const want = assignProjectColours(['id:alpha', 'id:beta'], { v: 1, projects: {} });
    expect(headingColour('id:alpha')).toBe(want.get('id:alpha'));
    expect(headingColour('id:beta')).toBe(want.get('id:beta'));
    expect(want.get('id:alpha')).not.toBe(want.get('id:beta'));
  });

  it('marks the folder rows of the Machine grouping the same way', () => {
    render('machine', two);
    const marks = [...host.querySelectorAll('[data-project-colour]')].map((e) => e.getAttribute('data-project-colour'));
    const want = assignProjectColours(['id:alpha', 'id:beta'], { v: 1, projects: {} });
    expect(marks.sort()).toEqual([want.get('id:alpha'), want.get('id:beta')].sort());
  });

  it('is changed from the Project heading\'s menu and kept on this device', () => {
    render('project', two);
    // The heading's ⋯ menu (docs/ux/sidebar-projects.md) holds the colour menu as its Colour entry.
    const button = host.querySelector<HTMLButtonElement>('[data-group="id:alpha"] button[aria-label="Actions for alpha"]');
    expect(button).not.toBeNull();
    act(() => button?.click());
    const colour = [...document.querySelectorAll<HTMLButtonElement>('[role=menu] [role=menuitem]')].find((b) => b.textContent?.trim().startsWith('Colour'));
    expect(colour).toBeDefined();
    act(() => colour?.click());
    const items = [...document.querySelectorAll<HTMLButtonElement>('[role=menu] [role=menuitemradio]')];
    expect(items.map((b) => b.getAttribute('aria-label') ?? b.textContent?.trim())).toEqual(['Teal', 'Violet', 'Sky', 'Mint', 'Custom colour…']);
    expect(items.filter((b) => b.getAttribute('aria-checked') === 'true').length).toBe(1);
    const other = items.find((b) => b.getAttribute('aria-checked') !== 'true' && !b.textContent?.toLowerCase().includes(headingColour('id:beta') ?? '-')) as HTMLButtonElement;
    const name = (other.getAttribute('aria-label') ?? other.textContent ?? '').trim().toLowerCase();
    act(() => other.click());
    expect(headingColour('id:alpha')).toBe(name);
    expect(localStorage.getItem(PROJECT_COLOURS_KEY)).toContain('id:alpha');
  });

  it('is not shown, nor offered, with one project', () => {
    render('project', [agent('a1', 'alpha', 'id:alpha'), agent('a2', 'alpha', 'id:alpha')]);
    expect(host.querySelector('[data-project-colour]')).toBeNull();
    expect(host.querySelector('button[aria-label="Colour of alpha"]')).toBeNull();
  });
});
