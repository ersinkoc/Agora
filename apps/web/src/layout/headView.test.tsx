// @vitest-environment jsdom
// An agent pane's head card has two views in the same room: the agent first (as it was), or its project first in large type, so a command
// does not go to the wrong project. A click on the name turns every pane's card, and the choice is kept on the device.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { applyEvent, emptyView, tiles } from '../net/view';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { AnswerGuard } from '../components/useAnswerGuard';
import type { TerminalSource } from '../terminal/source';
import { BUILTIN_REGISTRY, type HostActions } from './builtinPanels';
import { workspaceOf, type Action } from './engine';
import { HEAD_VIEW_KEY, setHeadView } from './headView';
import type { PanelState } from './panels';
import { LAYOUT_VERSION } from './tree';
import { Workspace } from './Workspace';

vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => <div data-test-terminal="" /> }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };
HTMLElement.prototype.setPointerCapture ??= () => {};
HTMLElement.prototype.hasPointerCapture ??= () => false;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); setHeadView('agent'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); document.body.replaceChildren(); setHeadView('agent'); localStorage.clear(); });

const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel => ({
  id, name: `claude · ${id}`, kind: 'claude', accent: 'var(--agent-sky)', state: 'working', machine: 'Laptop', machineId: 'laptop',
  workspace: `/w/${id}-shop`, project: `${id}-shop`, projectId: `id:${id}`, preview: '', terminal: true, ...over,
} as AgentTileModel);
const noop = () => {};
const actions = Object.freeze({ openAgent: noop, openFromHome: noop, openTool: noop, review: noop, history: noop, browse: noop, showNeeds: noop, showChanges: noop,
  dismiss: noop, answers: {} as AnswerGuard, chat: {} }) as unknown as HostActions;
const terminalFor = (): TerminalSource => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) });
const draw = (fleet: AgentTileModel[]) => {
  const pane = (a: AgentTileModel) => ({ type: 'pane' as const, id: `p-${a.id}`, panel: 'agent', bind: { agent: a.id } });
  const ws = workspaceOf({ version: LAYOUT_VERSION, root: fleet.length === 1 ? pane(fleet[0]!) : { type: 'split', direction: 'row', ratios: fleet.map(() => 1 / fleet.length), children: fleet.map(pane) } });
  const state: PanelState = { fleet, machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' };
  act(() => root.render(<div style={{ position: 'relative', width: 1000, height: 700 }}>
    <Workspace ws={ws} dispatch={(_x: Action) => {}} fleet={fleet} bindings={{ attention: new Map() }} narrow={false} panels={BUILTIN_REGISTRY} state={state} sources={{}} actions={actions} terminalFor={terminalFor} welcome={<p />} />
  </div>));
};
const who = (id: string) => host.querySelector<HTMLElement>(`[data-pane="p-${id}"] [data-pane-who]`)!;
const turn = (id: string) => who(id).querySelector<HTMLButtonElement>('button')!;
const text = (id: string, part: string) => who(id).querySelector(`[data-pane-who-${part}]`)?.textContent;

describe("a pane's head card, project first", () => {
  it('shows the agent first until the person turns it', () => {
    draw([agent('a')]);
    expect(who('a').dataset.headView).toBe('agent');
    expect(turn('a').getAttribute('aria-pressed')).toBe('false');
    expect(who('a').querySelector<HTMLElement>('.state-ring--s')?.dataset.ring).toBe('working');
    expect(who('a').querySelector('.kit-pill')).not.toBeNull();
  });

  it('turns every pane at once, names the project, the agent, the machine and the state, and keeps the choice', () => {
    draw([agent('a'), agent('b', { state: 'needs-you' })]);
    act(() => who('a').click());
    for (const [id, state] of [['a', 'working'], ['b', 'needs-you']] as const) {
      expect(who(id).querySelector('.pane-head__project')?.textContent).toBe(`${id}-shop`);
      expect(text(id, 'name')).toBe(`claude · ${id}`);
      expect(text(id, 'machine')).toBe('Laptop');
      // The state is a word as well as a ring (colour and motion are never the only sign).
      expect(text(id, 'state')).toBe(t(`state-${state}`));
      expect(who(id).querySelector('.state-ring')?.getAttribute('data-ring')).toBe(state);
      expect(who(id).title).toBe(`${id}-shop · claude · ${id} · Laptop · ${t(`state-${state}`)}`);
      // Two projects: each has its colour on its folder (ADR-0113).
      expect(who(id).querySelector('[data-project-colour]')).not.toBeNull();
    }
    expect(localStorage.getItem(HEAD_VIEW_KEY)).toBe('"project"');
    act(() => who('b').click());
    expect(who('a').dataset.headView).toBe('agent');
  });

  it('follows the choice made in another tab of the window', () => {
    draw([agent('a')]);
    act(() => { window.dispatchEvent(new StorageEvent('storage', { key: HEAD_VIEW_KEY, newValue: '"project"' })); });
    expect(who('a').dataset.headView).toBe('project');
    act(() => { window.dispatchEvent(new StorageEvent('storage', { key: HEAD_VIEW_KEY, newValue: 'not one of them' })); });
    expect(who('a').dataset.headView).toBe('agent');
  });

  it("takes its project's colour only in the project-first view, the same one in every pane of the project", () => {
    draw([agent('a'), agent('b'), agent('c', { projectId: 'id:a' })]);
    const head = (id: string) => host.querySelector<HTMLElement>(`[data-pane="p-${id}"] [data-pane-head]`)!;
    const tints = () => ['a', 'b', 'c'].map((id) => head(id).dataset.projectTint);
    expect(tints()).toEqual([undefined, undefined, undefined]);
    act(() => who('a').click());
    const first = tints();
    expect(first[0]).toBeTruthy();
    expect(first[1]).not.toBe(first[0]);
    expect(head('a').style.getPropertyValue('--project-strength')).toBe(`var(--project-${first[0]}-tint, var(--tint))`);
    expect(first[2]).toBe(first[0]);
    expect(head('a').style.getPropertyValue('--project')).toBe(`var(--agent-${first[0]})`);
    expect(who('a').querySelector('[data-project-colour]')?.getAttribute('data-project-colour')).toBe(first[0]);
    act(() => who('a').click());
    expect(tints()).toEqual([undefined, undefined, undefined]);
  });

  it('stays plain with one project alone, and for an agent outside any', () => {
    const tint = (id: string) => host.querySelector<HTMLElement>(`[data-pane="p-${id}"] [data-pane-head]`)!.dataset.projectTint;
    draw([agent('a')]);
    act(() => who('a').click());
    expect(tint('a')).toBeUndefined();
    draw([agent('a'), agent('b'), agent('c', { project: undefined, projectId: undefined })]);
    expect([!!tint('a'), tint('c')]).toEqual([true, undefined]);
  });

  it("names the folder of an agent outside any project, not its whole path", () => {
    setHeadView('project');
    draw([agent('a', { project: undefined, projectId: undefined, workspace: '/home/me/scratch' })]);
    expect(who('a').querySelector('.pane-head__project')?.textContent).toBe('scratch');
  });

  it('draws a failed agent as failed, in the ring and in words', () => {
    setHeadView('project');
    draw([agent('a', { state: 'finished', closed: true, exitCode: 1 })]);
    expect(who('a').querySelector('.state-ring')?.getAttribute('data-ring')).toBe('failed');
    expect(text('a', 'state')).toBe(t('fleet-failed'));
  });

  it("says the state above a conversation", () => {
    setHeadView('project');
    draw([agent('a', { terminal: false })]);
    expect(who('a').querySelector('[data-pane-who-state]')).not.toBeNull();
    expect(who('a').querySelector('.state-ring')).not.toBeNull();
  });

  it('uses the same font size, weight, avatar size, and row padding in both header views (t-17928)', () => {
    draw([agent('a'), agent('b')]);
    expect(who('a').querySelector('.state-ring--s')).not.toBeNull();
    act(() => who('a').click());
    expect(who('a').querySelector('.state-ring--s')).not.toBeNull();
    expect(who('a').querySelector('[data-project-colour] svg')?.getAttribute('class')).toContain('size-4');

    const webRoot = resolve(import.meta.dirname, '..');
    const panes = readFileSync(resolve(webRoot, 'design/parts/panes.css'), 'utf8');
    const header = readFileSync(resolve(webRoot, 'design/parts/agentHeader.css'), 'utf8');
    const shell = readFileSync(resolve(webRoot, 'shell/shell.css'), 'utf8');
    expect(panes).toContain('.pane-head__name, .pane-head__project { font-size: var(--text-body); font-weight: 600; color: var(--text); }');
    expect(panes).not.toContain('font-size: var(--text-display)');
    expect(panes).not.toContain('font-size: var(--text-20); gap: var(--space-1);');
    expect(panes).not.toContain("has(> [data-head-view='project']) { padding-block: 0; }");
    expect(header).not.toContain('.pane-head__project { font-size: var(--text-title); }');
    expect(shell).toContain('.shell-main :is(.pane-head__name, .pane-head__project) { font-size: var(--text-16); }');
  });

  it("keeps the state's own mark in a bar's card, for the widths where the ring gives way to the name", () => {
    setHeadView('project');
    draw([agent('a')]);
    expect(who('a').querySelector('.pane-head__mark')).not.toBeNull();
    expect(who('a').querySelector('.state-ring')).not.toBeNull();
    // The compact mark stays when switching to a conversation.
    draw([agent('a', { terminal: false })]);
    expect(who('a').querySelector('.pane-head__mark')).not.toBeNull();
  });

  it('is turned from the keyboard by the mark, which keeps the focus', () => {
    draw([agent('a')]);
    expect(turn('a').getAttribute('aria-label')).toBe(t('pane-head-turn'));
    act(() => { turn('a').focus(); turn('a').click(); }); // as Enter and Space press it: a click with no pointer (detail 0)
    expect(turn('a').getAttribute('aria-pressed')).toBe('true');
    expect(document.activeElement).toBe(turn('a'));
    // The name itself takes no focus, so a menu opened on it gives the focus to the pane, not to a button the next key would press.
    act(() => who('a').focus());
    expect(document.activeElement).not.toBe(who('a'));
  });

  it('is not turned by a drag of the pane, and a click leaves the focus on the pane', () => {
    draw([agent('a'), agent('b')]);
    const at = (type: string, x: number) => who('a').dispatchEvent(Object.assign(new MouseEvent(type, { bubbles: true, button: 0, clientX: x, clientY: 0 }), { pointerId: 1, pointerType: 'mouse' }));
    act(() => { at('pointerdown', 0); at('pointermove', 90); at('pointerup', 90); at('click', 90); });
    expect(who('a').dataset.headView).toBe('agent');
    act(() => { turn('a').focus(); turn('a').dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 })); });
    expect(who('a').dataset.headView).toBe('project');
    expect(document.activeElement).toBe(host.querySelector('[data-pane="p-a"]'));
  });
});

it('keeps the pane and terminal when the agent folder reports a new branch in either head view', () => {
  const view = emptyView();
  applyEvent(view, 1, { producerId: 'n', body: 'nodeOnline', nodeOnline: { nodeId: 'n', hostname: 'Laptop' } });
  const register = (at: number, branch: string) => applyEvent(view, at, {
    producerId: 'n', body: 'workspaceRegistered', workspaceRegistered: {
      workspaceId: 'd', nodeId: 'n', projectId: 'id:p', path: '/w/shop', gitRoot: '/w/shop', branch,
    },
  });
  register(2, '');
  applyEvent(view, 3, { producerId: 'n', body: 'agentWorkspaceBound', agentWorkspaceBound: { agentId: 'a', workspaceId: 'd' } });
  applyEvent(view, 4, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'a', nodeId: 'n', projectId: 'id:p', kind: 'codex' } });
  applyEvent(view, 5, { producerId: 'n', body: 'terminalOpened', terminalOpened: { terminalId: 't', agentId: 'a', nodeId: 'n' } });
  const show = () => draw(tiles(view));
  show();
  const id = 'n/a';
  const grip = who(id);
  const terminal = host.querySelector('[data-test-terminal]');
  expect(terminal).not.toBeNull();
  expect(grip.querySelector('[data-pane-who-branch]')).toBeNull();
  register(6, 'main');
  show();
  expect(text(id, 'branch')).toBe('main');
  act(() => grip.click());
  register(7, 'worktree/feature/checkout');
  show();
  expect(who(id)).toBe(grip);
  expect(text(id, 'folder')).toBe('shop');
  expect(text(id, 'machine')).toBe('Laptop');
  expect(text(id, 'branch')).toBe('worktree/feature/checkout');
  expect(grip.title).toContain('worktree/feature/checkout');
  expect(host.querySelector('[data-test-terminal]')).toBe(terminal);
});

it('only splits generated names and leaves no spare separator or branch mark outside Git', () => {
  draw([agent('a')]);
  const name = () => who('a').querySelector('[data-pane-who-name]');
  expect(name()?.querySelector('.pane-name__last')?.textContent).toBe('a');
  const where = who('a').querySelector<HTMLElement>('[data-pane-who-where]')!;
  expect(where.title).toBe('a-shop · Laptop');
  expect(where.lastElementChild?.hasAttribute('data-pane-who-machine')).toBe(true);
  draw([agent('a', { name: 'API · custom', autoName: 'claude · a' })]);
  expect(name()?.querySelector('.pane-name__last')).toBeNull();
  expect(name()?.textContent).toBe('API · custom');
});

it.each(['D:\\work\\scratch\\', '\\\\server\\share\\scratch\\', '/work/scratch/'])('shows just the folder but keeps the full path for %s', workspace => {
  draw([agent('a', { project: undefined, projectId: undefined, workspace })]);
  expect(text('a', 'folder')).toBe('scratch');
  expect(who('a').querySelector<HTMLElement>('[data-pane-who-where]')?.title).toContain(workspace);
  act(() => who('a').click());
  expect(text('a', 'folder')).toBe('scratch');
});
