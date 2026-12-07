// @vitest-environment jsdom
// t-3729: a tab's right-click menu closes many tabs at once (others, to the right, the group, all) and opens a closed one again; closing
// only closes the views, and the menu says the agents keep running.
import { act, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { AnswerGuard } from '../components/useAnswerGuard';
import type { TerminalSource } from '../terminal/source';
import { BUILTIN_REGISTRY, type HostActions } from './builtinPanels';
import { ContextMenuHost, closeContextMenu } from './ContextMenu';
import { forgetClosed, rememberClosed } from './closed';
import { type Action, type Workspace as WorkspaceState, reduce, workspaceOf } from './engine';
import type { PanelState } from './panels';
import { LAYOUT_VERSION, type LayoutNode, bindOf, panesOf } from './tree';
import { Workspace } from './Workspace';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); forgetClosed(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => closeContextMenu()); act(() => root.unmount()); host.remove(); });

const agent = (id: string, name: string): AgentTileModel => ({ id, name, accent: 'var(--agent-teal)', machine: 'Laptop', machineId: 'laptop', workspace: 'proj', project: 'proj', state: 'working', preview: '' });
const fleet = [agent('a', 'alpha'), agent('b', 'bravo'), agent('c', 'charlie'), agent('d', 'delta')];
const state: PanelState = Object.freeze({ fleet, machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' as const });
const none = () => {};
const actions: HostActions = Object.freeze({ openAgent: none, openFromHome: none, openTool: none, review: none, history: none, browse: none, showNeeds: none, showChanges: none, dismiss: none, answers: {} as AnswerGuard, chat: {} });
const pane = (id: string, agentId: string) => ({ type: 'pane' as const, id, panel: 'agent', bind: { agent: agentId } });
// a | b | c as tabs (b in front), and d beside them.
const start: LayoutNode = { type: 'split', direction: 'row', ratios: [0.5, 0.5], children: [{ type: 'tabs', active: 1, children: [pane('p1', 'a'), pane('p2', 'b'), pane('p3', 'c')] }, pane('p4', 'd')] };

let current: WorkspaceState;
function draw() {
  const dispatched: Action[] = [];
  const terminalFor = (): TerminalSource => ({ connect: () => ({ sendInput() {}, resize() {}, close() {} }) });
  function Harness() {
    const [cur, set] = useState(() => workspaceOf({ version: LAYOUT_VERSION, root: start }));
    current = cur;
    // As the console does: the panes a close takes are noted before it is applied.
    const dispatch = (a: Action) => { dispatched.push(a); rememberClosed(current, a); set((w) => reduce(w, a)); };
    return <div style={{ position: 'relative', width: 800, height: 600 }}>
      <Workspace ws={cur} dispatch={dispatch} fleet={fleet} bindings={{ attention: new Map() }} narrow={false}
        panels={BUILTIN_REGISTRY} state={state} sources={{}} actions={actions} terminalFor={terminalFor} welcome={<p />} />
      <ContextMenuHost />
    </div>;
  }
  act(() => root.render(<Harness />));
  return dispatched;
}

const tab = (id: string) => host.querySelector(`#tab-${id}`) as HTMLElement;
const rightClick = (el: Element) => act(() => { el.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: 30, clientY: 20 })); });
const items = () => [...document.body.querySelectorAll<HTMLButtonElement>('[role=menu] [role^=menuitem]')];
const item = (label: string) => items().find((b) => b.textContent?.startsWith(label)) as HTMLButtonElement;
const shown = () => panesOf(current.layout.root).map((p) => bindOf(p));

describe('a tab\'s right-click menu', () => {
  it('offers the close choices, the layout ones and Copy agent name; the many-closing ones say the agents keep running', () => {
    draw();
    rightClick(tab('p2'));
    expect(document.body.querySelector('[role=menu]')?.getAttribute('aria-label')).toBe('Tab options: bravo');
    expect(items().map((b) => b.querySelector('.truncate')?.textContent)).toEqual([
      'Close tab', 'Close other tabs', 'Close tabs to the right', 'Close all tabs here', 'Close all', 'Reopen closed tab',
      'Split right', 'Split down', 'Take out of the tabs', 'Maximize', 'Copy agent name',
    ]);
    expect(item('Close all tabs here').textContent).toContain('agents keep running');
    expect(item('Close all').textContent).toContain('agents keep running');
    // Nothing was closed yet.
    expect(item('Reopen closed tab').disabled).toBe(true);
    // The last tab has nothing to its right.
    act(() => closeContextMenu());
    rightClick(tab('p3'));
    expect(item('Close tabs to the right').disabled).toBe(true);
  });
  it('draws the one menu\'s rows (t-3977): icons, the keys the person has now, and why a row is unavailable', () => {
    draw();
    rightClick(tab('p3'));
    expect(item('Close tab').querySelector('[data-menu-icon] svg')).not.toBeNull();
    expect(item('Close tab').querySelector('kbd')?.textContent).toMatch(/W$/);
    expect(item('Reopen closed tab').querySelector('kbd')?.textContent).toMatch(/T$/);
    expect(item('Reopen closed tab').textContent).toContain('Nothing closed yet');
    expect(item('Close tabs to the right').textContent).toContain('No tab after this one');
    // A row that can be chosen says no reason.
    expect(item('Split right').textContent).not.toContain('Needs a wider window');
  });
  it('Close other tabs closes the rest of the group in one step and keeps the tab; Reopen brings the newest back', () => {
    const dispatched = draw();
    rightClick(tab('p1'));
    act(() => item('Close other tabs').click());
    expect(dispatched.at(-1)).toEqual({ type: 'close-many', panes: ['p2', 'p3'], keep: 'p1' });
    expect(shown()).toEqual(['a', 'd']);
    expect(current.focus).toBe('p1');
    rightClick(host.querySelector('[data-pane-label]') as Element);
    act(() => item('Reopen closed tab').click());
    expect(shown()).toEqual(['a', 'c', 'd']);
  });
  it('Close tabs to the right and Close all', () => {
    draw();
    rightClick(tab('p1'));
    act(() => item('Close tabs to the right').click());
    expect(shown()).toEqual(['a', 'd']);
    rightClick(host.querySelector('[data-pane-label]') as Element);
    act(() => item('Close all').click());
    expect(panesOf(current.layout.root).map((p) => p.panel)).toEqual(['empty']);
  });
  it('opens from the keyboard on the focused tab (Shift+F10), and the tab keys still work', () => {
    draw();
    const t2 = tab('p2');
    t2.focus();
    act(() => { t2.dispatchEvent(new KeyboardEvent('keydown', { key: 'F10', shiftKey: true, bubbles: true, cancelable: true })); });
    expect(document.body.querySelector('[role=menu]')?.getAttribute('aria-label')).toBe('Tab options: bravo');
    act(() => closeContextMenu());
    act(() => { tab('p2').dispatchEvent(new KeyboardEvent('keydown', { key: 'Delete', bubbles: true, cancelable: true })); });
    expect(shown()).toEqual(['a', 'c', 'd']);
  });
});
