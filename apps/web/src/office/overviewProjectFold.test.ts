import { describe, expect, it } from 'vitest';
import { campusOverview } from './overview';
import type { OfficeBuilding } from './model';
import type { BoardModel } from '../net/view';

describe('campusOverview projectId folding', () => {
  it('links building floors to project boards even when projectId differs by folded remote case', () => {
    const buildings = [
      {
        id: 'n1',
        name: 'box',
        online: true,
        floors: [{ id: 'f1', name: 'repo', projectId: 'github.com/Acme/Repo#root', agents: [{ id: 'a1' }], tasks: [] }],
      },
    ] as unknown as OfficeBuilding[];
    const boards = [
      {
        projectId: 'github.com/acme/repo#root',
        project: 'repo',
        tasks: [{ id: 't1', status: 'open' }],
      },
    ] as unknown as BoardModel[];
    const overview = campusOverview(buildings, boards, [], new Map());
    expect(overview.work).toHaveLength(1);
    expect(overview.work[0]?.floors).toHaveLength(1);
    expect(overview.work[0]?.floors[0]?.machine).toBe('n1');
  });
});
