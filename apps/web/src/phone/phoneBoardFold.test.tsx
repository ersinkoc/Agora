// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';

vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

import { doingOf, PhoneDetails } from './Phone';
import type { AgentTileModel } from '../model';
import type { BoardModel } from '../net/view';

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
  localStorage.clear();
  vi.unstubAllGlobals();
});

const boards: BoardModel[] = [
  {
    nodeId: 'hub',
    nodeName: 'Hub',
    projectId: 'github.com/other/project#1',
    project: 'other-repo',
    folders: [],
    tasks: [{
      id: 't0',
      taskId: 't0',
      title: 'Other task',
      status: 'open',
      owner: '',
      assignee: '',
      updatedMs: 1000,
    }],
  },
  {
    nodeId: 'hub',
    nodeName: 'Hub',
    projectId: 'github.com/org/repo#1',
    project: 'target-repo',
    folders: [],
    tasks: [{
      id: 't1',
      taskId: 't1',
      title: 'Target task',
      status: 'open',
      owner: '',
      assignee: '',
      updatedMs: 1000,
    }],
  },
] as unknown as BoardModel[];

it('selects remembered PhoneBoard when stored projectId differs by case or .git suffix', () => {
  localStorage.setItem('agora.shell.board.last', 'github.com/Org/Repo.git#1');
  act(() => root.render(
    <PhoneDetails
      tab="board"
      agents={[]}
      boards={boards}
      messages={[]}
      onBack={() => {}}
      onOpen={() => {}}
    />,
  ));
  expect(host.textContent).toContain('Target task');
});

it('suppresses activity text in Phone doingOf when agent holds a claimed task on a board with differently-cased projectId', () => {
  const claimedBoards = [
    {
      projectId: 'github.com/acme/repo#root',
      project: 'repo',
      shared: true,
      tasks: [{ id: 't1', taskId: 't1', title: 'Fix bug', status: 'claimed', ownerId: 'n1/a1', owner: 'n1/a1', assignee: '' }],
    } as unknown as BoardModel,
  ];
  const claimedAgent = {
    id: 'n1/a1',
    name: 'a1',
    projectId: 'github.com/Acme/Repo#root',
    closed: false,
    activity: { toolKind: 1, tool: 'read', path: 'src/lib.rs', step: '', sinceMs: 0, cut: false },
  } as unknown as AgentTileModel;
  const idleAgent = { ...claimedAgent, id: 'n1/a2', name: 'a2' } as unknown as AgentTileModel;
  const fn = doingOf(claimedBoards);
  expect(fn(claimedAgent)).toBeUndefined();
  expect(fn(idleAgent)).toBeTruthy();
});
