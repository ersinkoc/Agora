import { expect, it } from 'vitest';
import type { BoardModel } from '../net/view';
import { currentTaskTarget } from './boardTaskNavigation';

it('matches board in currentTaskTarget when projectId differs by case or .git suffix', () => {
  const boards = [{
    projectId: 'github.com/org/repo#1',
    tasks: [{
      id: 't1',
      context: { agentId: 'n1/a1', path: '/repo', branch: 'main', online: true, conversation: true },
    }],
  }] as unknown as BoardModel[];

  expect(currentTaskTarget(boards, { projectId: 'github.com/Org/Repo.git#1', taskId: 't1', agentId: 'n1/a1' }, 'conversation')).toBe(true);
});
