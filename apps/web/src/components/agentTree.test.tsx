// @vitest-environment jsdom
// t-15767: a machine's agents read as one tree. A project inside it folds, says its counts while it is folded, and stays folded on this device.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { unfoldAll } from '../net/foldedGroups';
import type { MachineModel } from '../net/view';
import { Explorer } from './Explorer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); unfoldAll(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); unfoldAll(); });

const noop = () => {};
const agent = (id: string, project: string, more: Partial<AgentTileModel> = {}): AgentTileModel => ({ id: `laptop/${id}`, name: id, kind: 'claude', accent: 'var(--agent-teal)',
  machine: 'laptop', machineId: 'laptop', workspace: `/w/${project}`, project, projectId: `p-${project}`, preview: '', state: 'idle', ...more });
const fleet = [agent('a1', 'shop', { state: 'needs-you' }), agent('a2', 'shop', { state: 'working', parentId: 'laptop/a1', parentName: 'a1' }), agent('a3', 'api'),
  agent('b1', 'api', { machine: 'desk', machineId: 'desk' })];
const machines = ['laptop', 'desk'].map((id) => ({ id, name: id, os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 })) as MachineModel[];
const render = () => act(() => root.render(<Explorer embedded by="machine" onBy={noop} spread={new Map()} fleet={fleet} machines={machines} open={[]} current=""
  projects={[]} project="" onProject={noop} onToggle={noop} onCollapse={noop} onDismiss={noop} />));
const folder = (key: string) => [...host.querySelectorAll<HTMLButtonElement>('[data-machine-id=laptop] [data-tree-folder]')].find((b) => b.textContent?.includes(key));
const rows = () => [...host.querySelectorAll<HTMLElement>('[data-machine-id=laptop] [data-agent-row]')].map((r) => r.dataset.agentRow);

it('joins a group of several agents with a line, and one agent with none', () => {
  render();
  expect(host.querySelector('[data-machine-id=laptop]')?.hasAttribute('data-tree')).toBe(true);
  expect(host.querySelector('[data-machine-id=desk]')?.hasAttribute('data-tree')).toBe(false);
  expect(host.querySelector('[data-machine-id=desk] .ide-group__head [data-group-counts-wide]')?.textContent).toBe('');
  expect(host.querySelector('[data-agent-row="laptop/a2"]')?.closest('li')?.dataset.helper).toBe('1');
});

it('folds a project inside a machine, with its counts, and keeps it folded', () => {
  render();
  expect(rows()).toEqual(['laptop/a1', 'laptop/a2', 'laptop/a3']);
  expect(folder('shop')?.getAttribute('aria-expanded')).toBe('true');
  expect(folder('shop')?.querySelector('[data-group-counts]')).toBeNull();
  act(() => folder('shop')?.click());
  expect(rows()).toEqual(['laptop/a3']);
  expect(folder('shop')?.getAttribute('aria-expanded')).toBe('false');
  expect(folder('shop')?.querySelector<HTMLElement>('[data-group-counts]')?.title).toBe('2 agents · 1 needs you · 1 working');
  act(() => root.unmount());
  root = createRoot(host);
  render();
  expect(rows()).toEqual(['laptop/a3']);
  act(() => folder('shop')?.click());
  expect(rows()).toHaveLength(3);
});
