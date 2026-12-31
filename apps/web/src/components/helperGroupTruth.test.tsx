// @vitest-environment jsdom
// t-18072: headings describe every row below them; a waiting copy hands focus back to its ordinary row.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { unfoldAll } from '../net/foldedGroups';
import { unfoldHelpers } from '../net/helperFolds';
import { chooseListView, chooseWorkingDetail } from '../net/listView';
import type { GroupBy } from '../net/fleet';
import type { MachineModel } from '../net/view';
import { resetProjectList } from '../net/projectList';
import { Explorer } from './Explorer';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const noop = () => {};
const base = { machine: 'Laptop', machineId: 'laptop', project: 'Project A', projectId: 'project-a', workspace: '/a',
  preview: '', accent: 'var(--agent-teal)', kind: 'claude', state: 'idle' } as const;
const starter: AgentTileModel = { ...base, id: 'laptop/starter', name: 'Starter' };
const helper: AgentTileModel = { ...base, id: 'laptop/helper', name: 'Helper', kind: 'codex', state: 'working', parentId: starter.id, parentName: starter.name };
const machines = [{ id: 'laptop', name: 'Laptop', os: 'windows', online: true, agentsRunning: 2, lastSeenMs: 0 }] as MachineModel[];
let host: HTMLElement, root: Root;
beforeEach(() => {
  localStorage.clear(); resetProjectList(); unfoldAll(); unfoldHelpers(); setLanguage('en'); chooseWorkingDetail(false); chooseListView('card');
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {} }));
  vi.spyOn(Element.prototype, 'clientWidth', 'get').mockReturnValue(900);
  host = document.createElement('div'); host.className = 'shell-side'; document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); resetProjectList(); unfoldAll(); unfoldHelpers(); localStorage.clear(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });
const draw = (by: GroupBy, fleet: AgentTileModel[], embedded = true) => act(() => root.render(<Explorer embedded={embedded} by={by} onBy={noop}
  fleet={fleet} machines={machines} spread={new Map()} open={[]} current="" projects={[]} project="" onProject={noop}
  onToggle={noop} onCollapse={noop} onDismiss={noop} />));
const row = (id: string, place = 'list') => host.querySelector<HTMLElement>(`[data-agent-place="${place}"] [data-agent-row="${id}"]`);
const ownGroup = (id: string) => row(id)?.closest('[data-project-row], [data-group]');
const projectOf = (id: string) => ownGroup(id)?.getAttribute('data-project-row') ?? ownGroup(id)?.getAttribute('data-group');
const namesStarter = () => expect(row(helper.id)?.closest('li')?.textContent).toContain('started by Starter');

it('keeps a working helper under Working when its starter is idle, even with Idle folded', () => {
  draw('state', [starter, helper]);
  expect(ownGroup(starter.id)?.getAttribute('data-group')).toBe('idle');
  expect(ownGroup(helper.id)?.getAttribute('data-group')).toBe('working');
  expect(row(helper.id)?.closest('li')?.hasAttribute('data-helper')).toBe(false);
  namesStarter();
  const idle = host.querySelector<HTMLButtonElement>('[data-group="idle"] .ide-group__head [aria-expanded]');
  expect(idle).not.toBeNull();
  act(() => idle!.click());
  expect(row(starter.id)).toBeNull();
  expect(row(helper.id)).not.toBeNull();
});

it('keeps a waiting helper in project B when its starter belongs to project A', () => {
  draw('project', [starter, { ...helper, project: 'Project B', projectId: 'project-b', workspace: '/b', state: 'needs-you' }]);
  expect(projectOf(starter.id)).toBe('project-a');
  expect(projectOf(helper.id)).toBe('project-b');
  expect(row(helper.id)?.closest('li')?.hasAttribute('data-helper')).toBe(false);
  namesStarter();
});

it('keeps a codex helper under Codex when its starter is Claude', () => {
  draw('kind', [starter, helper]);
  expect(ownGroup(starter.id)?.getAttribute('data-group')).toBe('claude');
  expect(ownGroup(helper.id)?.getAttribute('data-group')).toBe('codex');
  expect(row(helper.id)?.closest('li')?.hasAttribute('data-helper')).toBe(false);
  namesStarter();
});

it('returns focus from the old waiting copy More to the same agent ordinary row when it works again', () => {
  const agent: AgentTileModel = { ...starter, state: 'needs-you' };
  draw('project', [agent], false);
  const more = host.querySelector<HTMLButtonElement>(`[data-agent-place="waiting"] [data-agent-more="${agent.id}"]`);
  expect(more).not.toBeNull();
  act(() => more!.click());
  const less = host.querySelector<HTMLButtonElement>('[data-agent-place="waiting"] [data-agent-less]');
  expect(less).not.toBeNull();
  act(() => less!.focus());
  expect(document.activeElement).toBe(less);
  draw('project', [{ ...agent, state: 'working' }], false);
  expect(row(agent.id, 'waiting')).toBeNull();
  expect(row(agent.id)).not.toBeNull();
  expect(host.querySelector('[data-agent-back]')).toBeNull();
  expect(document.activeElement).toBe(row(agent.id));
});
