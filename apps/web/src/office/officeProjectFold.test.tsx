// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { chooseMachineColour } from '../net/machineColour';
import { MiddleEllipsis } from '../components/MiddleEllipsis';
import { setLanguage } from '../i18n';

import { deferredPart } from '../components/deferredPart';
import { appUpdated } from '../net/preloadError';

const createScene = vi.hoisted(() => vi.fn());
const updateScene = vi.hoisted(() => vi.fn());
vi.mock('./scene', () => ({
  OfficeScene: class {
    update = updateScene;
    constructor() {
      createScene();
      return new Proxy(this, {
        get: (target, prop) => (prop in target ? (target as Record<PropertyKey, unknown>)[prop] : () => {}),
      });
    }
  },
}));

import { releaseContext } from './releaseContext';
import { Renderer, preloadRenderer } from './rendererPart';
import Office, { activeRepositoryNode, type OfficeState } from './Office';

// A missing part is called an update only when the hub's page names another build (t-19463).
vi.mock('../net/partFiles', () => ({ capturePartFiles: () => {}, verifyPartFiles: async () => 'updated' }));

let host: HTMLDivElement;
let root: Root;

beforeEach(async () => {
  await preloadRenderer();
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
  const draw = (value: OfficeState) => act(() => root.render(<Office Renderer={Renderer} state={value} onOpen={() => {}} />));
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
  act(() => root.render(<Office Renderer={Renderer} state={makeState('github.com/Org/Repo.git#1')} onOpen={() => {}} />));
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
  const draw = (planOnly: boolean) => act(() => root.render(<Office Renderer={Renderer} state={state} planOnly={planOnly} onOpen={() => {}} />));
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

it('waits with 3D after Plan until the last picture is done (t-19515)', () => {
  const state = makeState('github.com/org/repo#1');
  const draw = (planOnly: boolean) => act(() => root.render(<Office Renderer={Renderer} state={state} planOnly={planOnly} onOpen={() => {}} />));
  draw(false);
  draw(true);
  createScene.mockClear();
  vi.useFakeTimers();
  try {
    let drawn = false;
    const lose = vi.fn();
    releaseContext({ SYNC_GPU_COMMANDS_COMPLETE: 1, SYNC_STATUS: 2, SIGNALED: 3, fenceSync: () => ({}) as WebGLSync, flush: () => {}, deleteSync: () => {},
      isContextLost: () => false, getSyncParameter: () => (drawn ? 3 : 0) }, lose);
    draw(false);
    act(() => { vi.advanceTimersByTime(500); });
    expect(createScene).not.toHaveBeenCalled();
    expect(host.querySelector('.office-stage [data-loading]')).not.toBeNull();
    drawn = true;
    act(() => { vi.advanceTimersByTime(100); });
    expect(lose).toHaveBeenCalledTimes(1);
    expect(createScene).toHaveBeenCalledTimes(1);
  } finally { vi.useRealTimers(); }
});

it('shows a folded phone summary in the scene and opens the directory on a visit', () => {
  act(() => root.render(<Office Renderer={Renderer} state={makeState('github.com/org/repo#1')} onOpen={() => {}} onHandOff={() => {}} />));
  const summary = host.querySelector<HTMLButtonElement>('.office-summary-toggle')!;
  expect(summary.getAttribute('aria-expanded')).toBe('false');
  act(() => host.querySelector<HTMLButtonElement>('.office-building-tag')!.click());
  expect(summary.getAttribute('aria-expanded')).toBe('true');
  expect(host.querySelector<HTMLElement>('.office-inspector')!.hidden).toBe(false);
});

it('keeps Plan when the renderer arrives after leaving 3D', async () => {
  const state = makeState('github.com/org/repo#1');
  type Module = typeof import('./OfficeRenderer');
  let finish!: (value: Module) => void;
  const load = vi.fn(() => new Promise<Module>((resolve) => { finish = resolve; }));
  const Delayed = deferredPart(load).part('OfficeRenderer');
  const draw = (planOnly: boolean) => act(() => root.render(<Office Renderer={Delayed} planOnly={planOnly} state={state} onOpen={() => {}} />));
  createScene.mockClear();
  draw(true);
  expect(load).not.toHaveBeenCalled();
  draw(false);
  draw(true);
  await act(async () => finish(await import('./OfficeRenderer')));
  expect(createScene).not.toHaveBeenCalled();
  expect(host.querySelector('.office-machine')?.textContent).toContain('Laptop');
  draw(false);
  expect(createScene).toHaveBeenCalledTimes(1);
});

it('keeps the directory when the 3D part is missing', async () => {
  const Missing = deferredPart(async (): Promise<typeof import('./OfficeRenderer')> => { throw new Error('404'); }).part('OfficeRenderer');
  const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
  try {
    await act(async () => root.render(<Office Renderer={Missing} state={makeState('repo')} onOpen={() => {}} />));
    expect(host.querySelector('.office-stage [data-part-updated] button')).not.toBeNull();
    expect(host.querySelector('.office-machine')?.textContent).toContain('Laptop');
  } finally {
    errors.mockRestore();
    appUpdated.reset();
  }
});

it('places the waiting count and the machine in one group with two independent actions', () => {
  const state = makeState('repo');
  const fleet = [{ id: 'a', name: 'agent', machineId: 'node-1', machine: 'Laptop', state: 'needs-you', workspace: 'proj', project: 'proj', workspaceRef: { node: 'node-1', id: 'proj' } }] as unknown as OfficeState['fleet'];
  act(() => root.render(<Office Renderer={Renderer} state={{ ...state, fleet }} onOpen={() => {}} />));
  const group = host.querySelector('.office-building-group');
  expect(group?.querySelector('button.office-building-tag')?.textContent).toContain('Laptop');
  expect(group?.querySelector('button.office-needs-chip')?.getAttribute('aria-label')).toContain('Laptop');
});

it('returns to the directory when the browser cannot create WebGL', () => {
  createScene.mockImplementationOnce(() => { throw new Error('WebGL'); });
  act(() => root.render(<Office Renderer={Renderer} state={makeState('repo')} onOpen={() => {}} />));
  expect(host.querySelector('.office-stage')).toBeNull();
  expect(host.querySelector('.office-machine')?.textContent).toContain('Laptop');
  expect(host.querySelector('.office-inspector [role=status]')).not.toBeNull();
});

it.each(['tr', 'en'] as const)('keeps the distinguishing end of a shared machine name in %s', (lang) => {
  setLanguage(lang);
  const state = makeState('repo');
  const prefix = 'İstanbul · Yazılım Geliştirme ve Entegrasyon Merkezi · ';
  const machines = ['17', '18'].map((suffix, index) => ({ ...state.machines[0]!, id: 'node-' + (index + 1), name: prefix + suffix }));
  act(() => root.render(<Office Renderer={Renderer} state={{ ...state, machines }} planOnly onOpen={() => {}} />));
  const names = [...host.querySelectorAll('.office-machine strong .middle-ellipsis')];
  expect(names.map((name) => name.textContent)).toEqual(machines.map((m) => m.name));
  expect(names.map((name) => name.lastElementChild?.getAttribute('data-text')?.trim().slice(-2))).toEqual(['17', '18']);
});

it('does not split a flag emoji in a long name', () => {
  act(() => root.render(<MiddleEllipsis name="office-worker-🇹🇷1234567" />));
  expect(host.querySelector('.middle-ellipsis')?.lastElementChild?.getAttribute('data-text')).toBe('🇹🇷1234567');
});

it.each([true, false])('keeps focus on the place chosen from search by keyboard (planOnly=%s)', (planOnly) => {
  act(() => root.render(<Office Renderer={Renderer} state={makeState('github.com/org/repo#1')} planOnly={planOnly} onOpen={() => {}} />));
  const search = () => {
    const input = host.querySelector<HTMLInputElement>('.office-find [type=search]')!;
    input.focus();
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'Laptop');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(host.querySelector('.office-result')?.textContent).toContain('Laptop');
    return input;
  };
  const input = search();
  act(() => input.form!.requestSubmit());
  const checkHeading = () => {
    const heading = host.querySelector<HTMLElement>('.office-nav + section h3')!;
    expect(heading.textContent).toBe('Laptop');
    expect(document.activeElement === heading).toBe(true);
    expect(heading.tabIndex).toBe(-1);
  };
  checkHeading();
  // Choose the same place from the directory this time, using the result's keyboard click.
  search();
  const result = host.querySelector<HTMLButtonElement>('.office-result')!;
  result.focus();
  act(() => result.click());
  checkHeading();
  search();
  act(() => { host.querySelector('.office-result')!.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 })); });
  expect(document.activeElement).not.toBe(host.querySelector('.office-nav + section h3'));
});
