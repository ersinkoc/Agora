// @vitest-environment jsdom
import { savePlace } from '../shell/nav';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { workspaceOf } from '../layout/engine';
import { forgetLoaded, saveWorkspace } from '../layout/store';
import { LAYOUT_VERSION } from '../layout/tree';
import type { AgentTileModel } from '../model';
import { demoSource } from '../terminal/source';

vi.mock('../terminal/TerminalView', () => ({
  TerminalView: ({ label }: { label: string }) => <div data-terminal-label={label} />,
}));

import { buildTasksByProject, Console, tasksForProject } from './Console';
import type { BoardModel } from '../net/view';

let host: HTMLDivElement;
let root: Root;

beforeEach(() => {
  vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true);
  setLanguage('en');
  localStorage.clear();
  savePlace('agents');
  forgetLoaded();
  saveWorkspace({ ws: workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel: 'agent', bind: { agent: 'n1/a1' } } }), touched: true });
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

const makeAgent = (projectId: string): AgentTileModel => ({
  id: 'n1/a1',
  name: 'alpha-agent',
  kind: 'codex',
  accent: '#fff',
  machine: 'laptop',
  machineId: 'n1',
  workspace: '/work/repo',
  project: 'my-repo',
  projectId,
  branch: 'main',
  state: 'working',
  preview: '',
  terminal: true,
});

it('filters Explorer fleet by projectFilter in Console when projectId differs by case or .git suffix', () => {
  act(() => {
    root.render(
      <Console
        agents={[makeAgent('github.com/Org/Repo.git#1')]}
        machines={[{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: 0 }]}
        approvals={[]}
        boards={[]}
        messages={[]}
        terminalFor={() => demoSource('')}
        link="live"
        onOpen={() => {}}
        projectScope={{ selected: { id: 'github.com/org/repo#1', name: 'my-repo' }, select: () => {} }}
      />,
    );
  });
  expect(host.querySelector('aside[aria-label="Agents"]')?.textContent).toContain('alpha-agent');
});

it('finds board tasks in Console when agent.projectId and board.projectId differ by folded remote case', () => {
  const tasks = [{ id: 't1', taskId: 't1', title: 'Task 1', status: 'claimed', owner: 'n1/a1', assignee: '' }];
  const boards = [
    {
      projectId: 'github.com/acme/repo#root',
      project: 'repo',
      shared: true,
      tasks,
    } as unknown as BoardModel,
  ];
  const tasksOf = buildTasksByProject(boards);
  expect(tasksForProject(tasksOf, 'github.com/Acme/Repo#root')).toEqual(tasks);
  expect(tasksForProject(tasksOf, 'github.com/Acme/Other#root')).toEqual([]);
});

it('offers the start action instead of an empty agent picker, only when available', () => {
  saveWorkspace({ ws: workspaceOf({ version: LAYOUT_VERSION, root: { type: 'pane', id: 'p1', panel: 'empty' } }), touched: true });
  const start = vi.fn();
  const draw = (onStart?: () => void) => act(() => root.render(
    <Console agents={[]} machines={[{ id: 'n1', name: 'laptop', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0 }]}
      approvals={[]} messages={[]} terminalFor={() => demoSource('')} link="live" onOpen={() => {}} onStart={onStart} />,
  ));
  draw(start);
  const main = host.querySelector('main')!;
  expect(main.textContent).toContain('No agents yet');
  expect(main.textContent).not.toContain('Pick an agent');
  const button = () => [...main.querySelectorAll('button')].find((b) => b.textContent === 'Start an agent');
  act(() => { button()!.click(); });
  expect(start).toHaveBeenCalledWith();
  draw();
  expect(button()).toBeUndefined();
  expect(main.textContent).not.toContain('Pick an agent');
});
