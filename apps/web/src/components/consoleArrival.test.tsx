// @vitest-environment jsdom
import { savePlace } from '../shell/nav';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { requestPlace, requestProject, requestTool } from '../layout/requests';
import { reduce, workspaceOf } from '../layout/engine';
import { defaultLayout, MAX_PANES } from '../layout/tree';
import { drafts } from '../plugins/drafts';
import { runCommand } from '../keys/registry';
import { forgetClosed, rememberClosed, takeClosed } from '../layout/closed';
import { forgetLoaded, loadWorkspace, saveWorkspace } from '../layout/store';
import type { AgentTileModel } from '../model';
import { demoSource } from '../terminal/source';
import { Console } from './Console';

vi.mock('../terminal/TerminalView', () => ({
  TerminalView: ({ label }: { label: string }) => <div data-terminal-label={label} />,
}));

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  setLanguage('en');
  forgetClosed();
  localStorage.clear();
  savePlace('agents');
  forgetLoaded();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  localStorage.clear();
  forgetLoaded();
  document.body.innerHTML = '';
  vi.unstubAllGlobals();
});

const agent = (id: string): AgentTileModel => ({
  id: `n1/${id}`, name: id, kind: 'codex', accent: '#fff', machine: 'laptop', machineId: 'n1', workspace: '/work/repo', project: 'my-repo',
  projectId: 'repo#1', branch: 'main', state: 'working', preview: '', terminal: true,
});
const draw = (...ids: string[]) => renderAgents(ids.map(agent));
const renderAgents = (ids: AgentTileModel[]) => act(() => root.render(<Console agents={ids}
  machines={[{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: ids.length, lastSeenMs: 0 }]}
  approvals={[]} boards={[]} messages={[]} terminalFor={() => demoSource('')} link="live" onOpen={() => {}} />));
const front = () => [...host.querySelectorAll<HTMLElement>('[data-pane]')].map((p) => p.dataset.agent);

it('an agent that starts opens behind the one shown, in a window nobody arranged', () => {
  draw('one');
  expect(front()).toEqual(['n1/one']);
  draw('one', 'two');
  expect(front()).toEqual(['n1/one']);
  draw('three', 'one', 'two');
  expect(front()).toEqual(['n1/one']);
  expect([...host.querySelectorAll('[role=tab]')].filter((x) => /one|two|three/.test(x.textContent ?? ''))).toHaveLength(3);
});

it('a terminal the person starts in this window comes into sight, beside the one shown', () => {
  draw('one');
  act(() => requestTool({ panel: 'terminal', agent: 'n1/two', wait: true }));
  expect(front()).toEqual(['n1/one']);
  draw('one', 'two');
  expect(front()).toEqual(['n1/one', 'n1/two']);
});

it('an agent the person starts or asks for comes in front', () => {
  draw('one');
  draw('one', 'two');
  act(() => requestPlace('agents', 'n1/two'));
  expect(front()).toEqual(['n1/two']);
});

it('a click in the list on the agent in front leaves it there, and its tab still closes by its own ways', () => {
  draw('one', 'two');
  const row = (id: string) => host.querySelector<HTMLElement>(`[data-agent-row="n1/${id}"]`)!;
  act(() => row('one').click());
  expect(front()).toEqual(['n1/one']);
  act(() => row('two').click());
  act(() => row('two').click());
  expect(front()).toEqual(['n1/two']);
  act(() => { document.querySelector('[role=tab][id^=tab-][aria-selected=true]')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Delete', bubbles: true })); });
  expect(front()).toEqual(['n1/one']);
});

const many = Array.from({ length: MAX_PANES }, (_, i) => 'agent-' + i);
function full(count = MAX_PANES, waiting = -1) {
  const ws = reduce(workspaceOf(defaultLayout()), { type: 'preset', preset: '1x1', agents: many.slice(0, count).map(id => 'n1/' + id) });
  saveWorkspace({ ws, touched: true });
  renderAgents([...many, 'extra'].map((id, i) => i === waiting ? { ...agent(id), state: 'needs-you' } : agent(id)));
}

it.each(['list', 'link', 'terminal'])('a full saved layout offers room from the %s', (from) => {
  full();
  const release = drafts.register('n1/agent-1', () => 'keep this');
  try {
    act(() => {
      if (from === 'list') host.querySelector<HTMLElement>('[data-agent-row="n1/extra"]')!.click();
      else if (from === 'terminal') requestTool({ panel: 'terminal', agent: 'n1/extra' });
      else requestPlace('agents', 'n1/extra');
    });
    const dialog = document.querySelector('[data-pane-limit]');
    expect(dialog?.textContent).toContain('extra');
    expect(dialog?.querySelectorAll('[data-room-pane]')).toHaveLength(MAX_PANES);
    expect(dialog?.querySelector('[data-room-agent="n1/agent-1"] button')?.hasAttribute('disabled')).toBe(false);
    expect(dialog?.querySelector('[data-room-agent="n1/agent-1"]')?.textContent).toContain('Unsent draft');
    act(() => dialog!.querySelector<HTMLElement>('[data-room-oldest]')!.click());
    expect(document.querySelector('[data-pane-limit]')).toBeNull();
    expect(front()).toContain('n1/extra');
    expect(host.querySelector('[data-pane-count]')?.textContent).toContain('32');
  } finally { release(); }
});

it.each([23, 24])('the count only appears near capacity (%i)', count => {
  full(count);
  expect(host.querySelector('[data-pane-count]')?.textContent).toBe(count === 23 ? undefined : '24/32');
});

it('skips the waiting agent and recently viewed tabs, and keeps the rest in saved order', () => {
  full(MAX_PANES, 1);
  const click = (id: string) => act(() => host.querySelector<HTMLElement>(`[data-agent-row="n1/${id}"]`)!.click());
  click('agent-2');
  click('extra');
  const rooms = [...document.querySelectorAll<HTMLElement>('[data-room-agent]')];
  expect(rooms.slice(-2).map(row => row.dataset.roomAgent)).toEqual(['n1/agent-0', 'n1/agent-2']);
  expect(rooms[0]?.querySelector('button')?.disabled).toBe(false);
  expect(rooms[1]?.dataset.roomAgent).toBe('n1/agent-3');
  act(() => document.querySelector<HTMLElement>('[data-room-oldest]')!.click());
  click('agent-3');
  expect(document.querySelector('[data-pane-limit]')).toBeTruthy();
});

it('offers no automatic close when every pane has unsent words', () => {
  full();
  const release = many.map(id => drafts.register('n1/' + id, () => 'keep'));
  try {
    act(() => requestPlace('agents', 'n1/extra'));
    expect(document.querySelector('[data-room-oldest]')).toBeNull();
    expect(document.querySelectorAll('[data-room-agent] button:enabled')).toHaveLength(MAX_PANES);
    expect(document.querySelector('[data-pane-limit] [role=status]')?.textContent).toContain('Choose which pane');
    act(() => document.querySelector<HTMLElement>('[data-room-agent] button')!.click());
    expect(front()).toContain('n1/extra');
    expect(drafts.holdsText('n1/agent-1')).toBe(true);
  } finally { release.forEach(stop => stop()); }
});

it('a following tab comes forward out of zoom and a repeat selection keeps the arrangement', () => {
  const ws = workspaceOf({ version: 1, root: { type: 'tabs', active: 0, children: [
    { type: 'pane', id: 'one', panel: 'agent', bind: { agent: 'n1/one' } },
    { type: 'pane', id: 'follow', panel: 'agent', bind: { follow: 'selection' } },
  ] } });
  saveWorkspace({ ws: { ...ws, focus: 'one', zoom: 'one' }, touched: true });
  draw('one', 'two');
  const select = () => act(() => host.querySelector<HTMLElement>('[data-agent-row="n1/two"]')!.click());
  select();
  const shown = loadWorkspace().ws;
  expect(shown.zoom).toBeUndefined();
  expect(shown.focus).toBe('follow');
  expect(front()).toEqual(['n1/two']);
  select();
  expect(loadWorkspace().ws).toEqual(shown);
  expect(front()).toEqual(['n1/two']);
});

it('Reopen after making room at capacity offers the same choice, including after Cancel', () => {
  full();
  act(() => requestPlace('agents', 'n1/extra'));
  const accept = () => act(() => document.querySelector<HTMLElement>('[data-room-oldest]')!.click());
  accept();
  expect(front()).toContain('n1/extra');
  const reopen = () => act(() => { expect(runCommand('layout.reopen')).toBe(true); });
  reopen();
  expect(document.querySelector('[data-pane-limit]')?.textContent).toContain('agent-1');
  act(() => document.querySelector<HTMLButtonElement>('[data-pane-limit] > div:last-child button')!.click());
  expect(document.querySelector('[data-pane-limit]')).toBeNull();
  reopen();
  accept();
  expect(front()).toContain('n1/agent-1');
});

it('does not suggest closing a file or plugin panel that may hold local edits', () => {
  const children = many.map((id, i) => ({ type: 'pane' as const, id, panel: i === 1 ? 'files' : i === 2 ? 'plugin.sample' : 'agent', bind: { agent: 'n1/' + id } }));
  saveWorkspace({ ws: workspaceOf({ version: 1, root: { type: 'tabs', active: 0, children } }), touched: true });
  draw(...many, 'extra');
  act(() => requestPlace('agents', 'n1/extra'));
  expect(document.querySelector('[data-room-pane="agent-3"]')?.textContent).toContain('Closes first');
});

it('a disappearing target dismisses the choice without closing any pane', () => {
  full();
  const before = loadWorkspace().ws;
  act(() => requestPlace('agents', 'n1/extra'));
  expect(document.querySelector('[data-pane-limit]')).toBeTruthy();
  draw(...many);
  expect(document.querySelector('[data-pane-limit]')).toBeNull();
  expect(loadWorkspace().ws).toEqual(before);
});

it('a second Reopen cannot consume another pane during the choice, even if the first agent leaves', () => {
  full();
  for (const agent of ['n1/agent-2', 'n1/extra']) {
    const ws = reduce(workspaceOf(defaultLayout()), { type: 'open', agent });
    act(() => rememberClosed(ws, { type: 'close', pane: ws.focus! }));
  }
  act(() => { expect(runCommand('layout.reopen')).toBe(true); });
  expect(document.querySelector('[data-pane-limit]')).toBeTruthy();
  act(() => { expect(runCommand('layout.reopen')).toBe(false); });
  draw(...many);
  expect(document.querySelector('[data-pane-limit]')).toBeNull();
  expect(takeClosed(() => true)?.bind).toEqual({ agent: 'n1/extra' });
  act(() => { expect(takeClosed(() => true)?.bind).toEqual({ agent: 'n1/agent-2' }); });
});

it('reports the other project agents that did not fit', () => {
  full();
  renderAgents([...many.map(agent), ...['one','two','three'].map(id => ({ ...agent(id), projectId: 'other#2', project: 'other' }))]);
  act(() => requestProject('other#2'));
  expect(document.querySelector('[data-pane-limit]')?.textContent).toMatch(/2.*more agents/);
});

it('retries a split beside the new focus when its original target disappears', () => {
  full();
  act(() => { expect(runCommand('layout.split-right')).toBe(true); });
  expect(document.querySelector('[data-pane-limit]')).toBeTruthy();
  draw(...many.slice(1), 'extra');
  expect(document.querySelector('[data-pane-limit]')).toBeNull();
  expect(host.querySelector('[data-pane-count]')?.textContent).toBe('32/32');
  expect(front()).toHaveLength(2);
});

it('a project agent takes the front when a tab goes away during the choice', () => {
  full();
  const extra = { ...agent('extra'), projectId: 'other#2', project: 'other' };
  renderAgents([...many.map(agent), extra]);
  act(() => requestProject('other#2'));
  expect(document.querySelector('[data-pane-limit]')).toBeTruthy();
  renderAgents([...many.slice(0, -1).map(agent), extra]);
  expect(document.querySelector('[data-pane-limit]')).toBeNull();
  expect(front()).toEqual(['n1/extra']);
});
