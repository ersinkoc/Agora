import { describe, expect, it } from 'vitest';
import { pickTeamMapProject, teamMapProjects } from './TeamMap';
import type { BoardModel } from '../net/view';

describe('TeamMap projects and pick fold projectId', () => {
  it('deduplicates boards and resolves stored selection across folded remote case', () => {
    const boards = [
      { projectId: 'github.com/Acme/Other#root', project: 'alpha-other' },
      { projectId: 'github.com/Acme/Repo#root', project: 'repo' },
      { projectId: 'github.com/acme/repo#root', project: 'repo' },
    ] as unknown as BoardModel[];
    const projects = teamMapProjects(boards);
    expect(projects).toHaveLength(2);
    expect(pickTeamMapProject(projects, 'github.com/acme/repo#root')).toBe('github.com/Acme/Repo#root');
  });
});
