// @vitest-environment jsdom
import { savePlace } from '../shell/nav';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { requestPlace, requestTool } from '../layout/requests';
import { forgetLoaded } from '../layout/store';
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
const draw = (...ids: string[]) => act(() => root.render(<Console agents={ids.map(agent)}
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
