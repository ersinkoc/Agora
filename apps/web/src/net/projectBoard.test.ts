import { expect, it } from 'vitest';
import { boardKey, boardWriterKey, costByProject, emptyView, projectBoard, type BoardModel } from './view';

it('matches projectBoard when board.projectId differs by case or .git suffix', () => {
  const b1 = { projectId: 'github.com/Org/Repo.git#1', teamOnly: false };
  expect(projectBoard([b1], 'github.com/org/repo#1')).toBe(b1);

  const b2 = { projectId: 'github.com/Org/Repo.git#1', writer: { id: 'n1', name: 'Laptop', online: true }, teamOnly: true };
  expect(projectBoard([b2], 'github.com/org/repo#1')).toBe(b2);
});

it('sums spend in costByProject across folded remote project ids', () => {
  const v = emptyView();
  v.agents.set('n1/a1', { agentId: 'a1', nodeId: 'n1', worktreeId: 'w1', running: true } as never);
  v.agents.set('n2/a2', { agentId: 'a2', nodeId: 'n2', worktreeId: 'w2', running: true } as never);
  v.workspaces.set('ws1', { nodeId: 'n1', projectId: 'github.com/Acme/Repo#root', path: '/work/repo', gitRoot: '/work/repo', branch: 'main', managed: false, filesChanged: 0 });
  v.workspaces.set('ws2', { nodeId: 'n2', projectId: 'github.com/acme/repo#root', path: '/srv/repo', gitRoot: '/srv/repo', branch: 'main', managed: false, filesChanged: 0 });
  v.agentWorkspaces.set('n1/a1', 'ws1');
  v.agentWorkspaces.set('n2/a2', 'ws2');
  const perAgent = new Map<string, number>([
    ['n1/a1', 150],
    ['n2/a2', 250],
  ]);
  expect(costByProject(v, perAgent)).toEqual([{ label: 'repo', microUsd: 400 }]);
});

it('folds projectId in boardWriterKey so boardKey matches across remote case (F517103)', () => {
  const board = { projectId: 'github.com/Acme/Repo#root', writer: { id: 'n1', name: 'box' } } as BoardModel;
  expect(boardKey(board)).toBe(boardWriterKey('github.com/acme/repo#root', 'n1'));
});
