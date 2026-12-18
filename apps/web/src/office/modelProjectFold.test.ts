import { describe, expect, it } from 'vitest';
import { buildingProjects, officePlan, type OfficeBuilding } from './model';
import type { AgentTileModel } from '../model';
import type { BoardModel, MachineModel } from '../net/view';

describe('buildingProjects projectId folding', () => {
  it('merges floors whose projectId differs only by folded remote case', () => {
    const building = {
      id: 'n1',
      name: 'box',
      online: true,
      floors: [
        { id: 'f1', name: 'repo', projectId: 'github.com/Acme/Repo#root', agents: [{ id: 'a1' }] },
        { id: 'f2', name: 'repo', projectId: 'github.com/acme/repo#root', agents: [{ id: 'a2' }, { id: 'a3' }] },
        { id: 'f3', name: 'other', projectId: 'github.com/acme/other#root', agents: [{ id: 'a4' }] },
      ],
    } as unknown as OfficeBuilding;
    const rows = buildingProjects(building);
    expect(rows).toHaveLength(2);
    expect(rows.find((r) => r.name === 'repo')?.agents).toBe(3);
    expect(rows.find((r) => r.name === 'other')?.agents).toBe(1);
  });

  it('merges officePlan floors and marks assigned agents across folded remote case (F517105)', () => {
    const machines = [{ id: 'n1', name: 'box', online: true }] as MachineModel[];
    const fleet = [
      { id: 'n1/a1', name: 'a1', kind: 'claude', state: 'working', machineId: 'n1', projectId: 'github.com/Acme/Repo#root', project: 'Repo' },
    ] as AgentTileModel[];
    const boards = [
      {
        projectId: 'github.com/acme/repo#root',
        project: 'Repo',
        folders: [{ nodeId: 'n1' }],
        tasks: [{ id: 't1', status: 'claimed', ownerId: 'n1/a1' }],
        leases: [],
      },
    ] as unknown as BoardModel[];

    const buildings = officePlan(machines, fleet, boards, []);
    expect(buildings[0]?.floors).toHaveLength(1);
    expect(buildings[0]?.floors[0]?.agents[0]?.assigned).toBe(true);
  });
});
