// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { chooseMachineColour } from '../net/machineColour';
import { setLanguage } from '../i18n';

const updateScene = vi.hoisted(() => vi.fn());
vi.mock('./scene', () => ({
  CAMPUS_LIMIT: 16,
  DESK_LIMIT: 16,
  FLOOR_LIMIT: 16,
  boardKey: (m: string, f: string) => `${m}/${f}`,
  officeKey: (m: string, f?: string, a?: string) => [m, f, a].filter(Boolean).join('/'),
  OfficeScene: class {
    update = updateScene;
    constructor() {
      return new Proxy(this, {
        get: (target, prop) => (prop in target ? (target as Record<PropertyKey, unknown>)[prop] : () => {}),
      });
    }
  },
}));

import Office, { activeRepositoryNode, type OfficeState } from './Office';

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  setLanguage('en');
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

const makeState = (boardProjectId: string): OfficeState => ({
  fleet: [],
  machines: [{ id: 'node-1', name: 'Laptop', online: true }],
  approvals: [],
  boards: [
    {
      nodeId: 'node-1',
      nodeName: 'Laptop',
      projectId: 'github.com/org/repo#1',
      project: 'repo',
      writer: true,
      folders: [],
      tasks: [],
    },
    {
      nodeId: 'node-2',
      nodeName: 'Server',
      projectId: boardProjectId,
      project: 'repo',
      writer: false,
      folders: [],
      tasks: [{
        id: 't1',
        taskId: 't1',
        title: 'Fix bug',
        status: 'open',
        owner: '',
        assignee: '',
        updatedMs: 1000,
      }],
    },
  ],
  messages: [],
  link: { state: 'live' },
  locations: new Map(),
  notice: undefined,
}) as unknown as OfficeState;

it('updates the scene and compact label when a machine changes colour or goes offline', () => {
  const state = makeState('github.com/org/repo#1');
  const draw = (value: OfficeState) => act(() => root.render(<Office state={value} onOpen={() => {}} />));
  const tag = () => host.querySelector<HTMLElement>('.office-building-tag')!;
  try {
    draw(state);
    act(() => chooseMachineColour('node-1', '#ffbf00'));
    expect(tag().dataset.officeColour).toBe('#ffbf00');
    expect(updateScene.mock.lastCall?.[3].get('node-1')).toBe('#ffbf00');
    draw({ ...state, machines: state.machines.map((m) => ({ ...m, online: false })) });
    expect(tag().dataset.officeColour).toBeUndefined();
    expect(updateScene.mock.lastCall?.[0][0].online).toBe(false);
  } finally {
    act(() => chooseMachineColour('node-1', undefined));
  }
});

it('finds repositoryBoard for selected project in GitHub pane when board.projectId differs by case or .git suffix', async () => {
  act(() => root.render(<Office state={makeState('github.com/Org/Repo.git#1')} onOpen={() => {}} />));
  const githubBtn = [...host.querySelectorAll('button')].find((b) => b.textContent?.includes('GitHub'))!;
  await act(async () => { githubBtn.click(); });
  const select = host.querySelector<HTMLSelectElement>('.office-project-filter select')!;
  await act(async () => {
    const set = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')!.set!;
    set.call(select, select.options[1]!.value);
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
  expect(host.textContent).toContain('Open project board');
});

it('activeRepositoryNode matches repository projectId against selected projectId after folding', () => {
  const repo = { projectId: 'github.com/Acme/Repo#abc123', node: 'node-1' };
  expect(activeRepositoryNode('github', repo, 'github.com/acme/repo#abc123')).toBe('node-1');
  expect(activeRepositoryNode('github', repo, 'github.com/acme/other#abc123')).toBeUndefined();
  expect(activeRepositoryNode('board', repo, 'github.com/acme/repo#abc123')).toBeUndefined();
});

it('keeps the complete directory usable without a renderer and returns to a live scene', () => {
  const state = makeState('github.com/org/repo#1');
  const draw = (planOnly: boolean) => act(() => root.render(<Office state={state} planOnly={planOnly} onOpen={() => {}} />));
  updateScene.mockClear();
  draw(true);
  expect(updateScene).not.toHaveBeenCalled();
  expect(host.querySelector('.office-stage')).toBeNull();
  expect(host.querySelector('.office-machine')?.textContent).toContain('Laptop');
  expect(host.querySelector('.office-find select')).not.toBeNull();
  expect(host.querySelector('.office-find [type=search]')).not.toBeNull();
  expect(host.querySelector('.office-find .office-filter')).not.toBeNull();
  act(() => host.querySelector<HTMLButtonElement>('.office-machine')!.click());
  expect(host.querySelector('.office-open-machine')?.getAttribute('href')).toBe('#/machines/node-1');
  draw(false);
  expect(updateScene.mock.lastCall?.[1].machine).toBe('node-1');
  expect(host.querySelector('.office-stage')).not.toBeNull();
});

it('shows a folded phone summary in the scene and opens the directory on a visit', () => {
  act(() => root.render(<Office state={makeState('github.com/org/repo#1')} onOpen={() => {}} onHandOff={() => {}} />));
  const summary = host.querySelector<HTMLButtonElement>('.office-summary-toggle')!;
  expect(summary.getAttribute('aria-expanded')).toBe('false');
  act(() => host.querySelector<HTMLButtonElement>('.office-building-tag')!.click());
  expect(summary.getAttribute('aria-expanded')).toBe('true');
  expect(host.querySelector<HTMLElement>('.office-inspector')!.hidden).toBe(false);
});
