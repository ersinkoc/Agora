// @vitest-environment jsdom
// t-4239 (R3-2, the 0.3.60 shots): an agent pane's head is one info line. Its state as a dot and a word at the start, each fact once (the
// files it changed, how long it ran, its tokens, who started it), no row for the agent's address and no second row for its state; the
// address is copied from the pane's ⋯.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import type { AnswerGuard } from '../components/useAnswerGuard';
import type { TerminalSource } from '../terminal/source';
import { BUILTIN_REGISTRY, type HostActions } from './builtinPanels';
import { reduce, workspaceOf, type Action } from './engine';
import type { PanelState } from './panels';
import { LAYOUT_VERSION } from './tree';
import { Workspace } from './Workspace';
import { shortCount } from '../components/sessionChoice';

// The terminal is lazy: under load it can arrive during a test, and xterm needs a layout jsdom does not have.
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); document.body.replaceChildren(); localStorage.clear(); vi.restoreAllMocks(); });

const a: AgentTileModel = {
  id: 'laptop/agent-3', name: 'shell · teal', kind: 'shell', accent: 'var(--agent-teal)', state: 'idle', machine: 'Laptop', machineId: 'laptop',
  workspace: '/w/webshop', project: 'webshop', projectId: 'id:webshop', branch: 'main', preview: '$ ls\nREADME.md', terminal: true,
  filesChanged: 1, startedMs: 0, tokens: 12_000, parentName: 'claude · mint',
};
const noop = () => {};
const state: PanelState = Object.freeze({ fleet: [a], machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 125_000, link: 'live' as const });
const actions = Object.freeze({ openAgent: noop, openFromHome: noop, openTool: noop, review: noop, history: noop, browse: noop, showNeeds: noop, showChanges: noop, dismiss: noop,
  answers: {} as AnswerGuard, chat: {}, closeAgent: async () => undefined }) as HostActions;
const terminalFor = (): TerminalSource => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) });
const draw = (agent = a, panel = 'agent') => {
  const ws = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel, bind: { agent: agent.id } } });
  act(() => root.render(<div style={{ position: 'relative', width: 1000, height: 700 }}>
    <Workspace ws={ws} dispatch={(_x: Action) => {}} fleet={[agent]} bindings={{ attention: new Map() }} narrow={false} panels={BUILTIN_REGISTRY} state={{ ...state, fleet: [agent] }} sources={{}}
      actions={actions} terminalFor={terminalFor} welcome={<p />} />
  </div>));
};
it('moves keyboard focus into the surviving pane when the focused Close pane button disappears', () => {
  let ws = workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel: 'agent', bind: { agent: a.id } } });
  ws = reduce(ws, { type: 'split', pane: 'p1', direction: 'row', panel: 'empty' });
  const render = () => root.render(<Workspace ws={ws} dispatch={(action) => { ws = reduce(ws, action); render(); }}
    fleet={[a]} bindings={{ attention: new Map() }} narrow={false} panels={BUILTIN_REGISTRY} state={state} sources={{}}
    actions={actions} terminalFor={terminalFor} welcome={<p />} />);
  act(render);
  const close = host.querySelector<HTMLButtonElement>('button[aria-label="Close pane"]')!;
  act(() => { close.focus(); close.click(); });
  const remaining = host.querySelectorAll('[data-pane]');
  expect(remaining).toHaveLength(1);
  expect(document.activeElement === remaining[0]).toBe(true);
});

// What is on screen: screen-reader words (a status dot's own name) do not count.
const count = (text: string) => { const shown = host.cloneNode(true) as HTMLElement; shown.querySelectorAll('.sr-only').forEach((e) => e.remove()); return (shown.textContent ?? '').split(text).length - 1; };

describe('an agent pane\'s head (t-4239)', () => {
  // t-4420 (R5-3): the state, the machine and the project moved up into the pane's head card; the info line keeps the rest.
  it('keeps the count and state in the head and opens usage and agent details', () => {
    draw();
    const info = host.querySelector<HTMLElement>('[data-agent-info]');
    expect(info).not.toBeNull();
    expect(info?.querySelector('[data-agent-state]')).toBeNull();
    expect(host.querySelector('[data-pane-head] [data-pane-who-state]')?.textContent?.trim()).toBe(t('state-idle'));
    expect(host.querySelector('[data-pane-view=changes] [data-pane-view-count]')?.textContent).toBe('1');
    expect(count(t('state-idle'))).toBe(1);
    expect(host.querySelector('[data-agent-address]')).toBeNull();
    act(() => host.querySelector<HTMLButtonElement>('[data-head-usage]')!.click());
    expect(document.querySelector('[data-conversation-line]')?.textContent).toContain(t('agent-tokens', { count: shortCount(12_000) }));
  });

  it('opens the parent and location from the pane menu', () => {
    draw();
    act(() => host.querySelector<HTMLButtonElement>('[data-pane-tools] button[aria-haspopup=menu]')!.click());
    const item = [...document.querySelectorAll<HTMLElement>('[role=menuitem]')].find(el => el.textContent?.trim() === t('agent-head-about'));
    act(() => item!.click());
    const about = document.querySelector('[data-agent-about]');
    expect(about?.textContent).toContain(t('helper-started-by', { name: 'claude · mint' }));
    expect(about?.textContent).toContain(a.workspace);
  });

  it.each(['agent', 'conversation'])('shows a live conversation’s state once in the %s panel', (panel) => {
    draw({ ...a, terminal: false }, panel);
    expect(host.querySelector('[data-pane-head] [data-pane-who-state]')?.textContent?.trim()).toBe(t('state-idle'));
    expect(host.querySelector('[data-chat-header]')).toBeNull();
    expect(count(t('state-idle'))).toBe(1);
  });

  it.each(['files', 'agent'])('keeps state in the %s pane when no live conversation status is shown', (panel) => {
    draw({ ...a, terminal: false, closed: panel === 'agent' }, panel);
    expect(host.querySelector('[data-pane-head] [data-pane-who-state]')?.textContent?.trim()).toBe(t('state-idle'));
    expect(host.querySelector('[data-chat-header] [data-state-pill]')).toBeNull();
  });

  it('copies the agent\'s address from the pane\'s ⋯', async () => {
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
    draw();
    act(() => { host.querySelector<HTMLButtonElement>(`[aria-label^="${t('layout-pane-menu', { name: '' }).trim()}"]`)?.click(); });
    const item = [...document.querySelectorAll<HTMLElement>('[role^=menuitem]')].find((m) => m.textContent?.trim() === t('agent-address-copy'));
    expect(item).toBeDefined();
    await act(async () => { item?.click(); await Promise.resolve(); });
    expect(writeText).toHaveBeenCalledWith('laptop/agent-3');
  });
});
