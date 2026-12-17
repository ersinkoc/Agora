// @vitest-environment jsdom
// t-3977 (docs/ux/shell-chrome.md "Second area"): in the window shell the agent list's head is the filter and a project button on one row
// (the window's own menu, not the browser's select), then "show agents by" as four tabs that never cut a word. The old frame keeps its
// select and its segmented control.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import type { GroupBy } from '../net/fleet';
import { Explorer } from './Explorer';
import { projectItems } from './AgentListHead';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const noop = () => {};
const agent: AgentTileModel = { id: 'laptop/agent-1', name: 'claude · teal', kind: 'claude', accent: 'var(--agent-teal)', machine: 'laptop', machineId: 'laptop',
  workspace: '/w/shop', project: 'shop', projectId: 'p-shop', preview: '', state: 'working' };
const machines = [{ id: 'laptop', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: Date.now() }] as MachineModel[];
const projects = [['p-shop', { name: 'shop', machines: new Set(['laptop']), agents: 1 }], ['p-api', { name: 'api', machines: new Set(['laptop', 'desk']), agents: 3 }]] as const;

const render = (embedded: boolean, by: GroupBy = 'machine', onBy: (b: GroupBy) => void = noop, project = '') =>
  act(() => root.render(<Explorer embedded={embedded} by={by} onBy={onBy} spread={new Map()} fleet={[agent]} machines={machines} open={[]} current=""
    projects={projects} project={project} onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));

describe('the shell agent list head', () => {
  it('puts the filter and the project button on one row, with no select', () => {
    render(true);
    const head = host.querySelector('.agent-list-head') as HTMLElement;
    expect(head.querySelector('input[type=search]')).not.toBeNull();
    const pick = head.querySelector<HTMLButtonElement>('.agent-list-head__project');
    expect(pick?.getAttribute('aria-haspopup')).toBe('menu');
    expect(pick?.textContent).toBe('All projects');
    // S5: with every project shown the button is its icon (the name hidden), and its label still says the choice.
    expect(pick?.querySelector('[data-project-picked]')?.classList.contains('hidden')).toBe(true);
    expect(pick?.getAttribute('aria-label')).toBe('Project: All projects');
    expect(host.querySelector('select')).toBeNull();
    render(true, 'machine', noop, 'p-api');
    expect(host.querySelector('[data-project-picked]')?.textContent).toBe('api');
    expect(host.querySelector('[data-project-picked]')?.classList.contains('hidden')).toBe(false);
  });

  it('offers All projects, then each project with a check and its agent count, then Add a project', () => {
    const items = projectItems(projects, 'p-api', noop, noop);
    expect(items.map((x) => [x.label, x.checked, x.hint])).toEqual([['All projects', false, undefined], ['shop', false, '1'], ['api', true, '3'], ['Add a project', undefined, undefined]]);
    expect(projectItems(projects, '', noop).map((x) => x.label)).toEqual(['All projects', 'shop', 'api']);
  });

  it('shows agents by four tabs, the chosen one selected, the arrows moving the choice', () => {
    let chosen: GroupBy = 'project';
    render(true, 'project', (b) => { chosen = b; });
    const tabs = [...host.querySelectorAll<HTMLButtonElement>('[role=tablist] [role=tab]')];
    expect(tabs.map((x) => x.textContent)).toEqual(['Machine', 'Project', 'Agent', 'State']);
    expect(tabs.map((x) => x.getAttribute('aria-selected'))).toEqual(['false', 'true', 'false', 'false']);
    expect(tabs.map((x) => x.tabIndex)).toEqual([-1, 0, -1, -1]);
    act(() => tabs[1]!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true })));
    expect(chosen).toBe('kind');
    act(() => tabs[1]!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true })));
    expect(chosen).toBe('machine');
  });

  it('keeps the old frame as it was: its select and no tabs', () => {
    render(false);
    expect(host.querySelector('select')).not.toBeNull();
    expect(host.querySelector('.agent-list-head')).toBeNull();
    expect(host.querySelector('[role=tablist]')).toBeNull();
  });
});
