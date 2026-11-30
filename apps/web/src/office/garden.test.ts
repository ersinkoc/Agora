import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { BASE_FLOOR_Y, deskPosition } from './floorPlan';
import { LEVEL_H } from './scenery';
import { gardenPosition, gardenRoutes, moveInGarden, placeInGarden, placeOnBoardWalk, placeOnRecall, projectTrip, remainingRecall } from './garden';
import type { AgentTileModel } from '../model';
import type { BoardModel, MachineModel } from '../net/view';
import { officePlan, onBreak } from './model';

describe('the garden', () => {
  const lot = new Vector3(12, 0, 7);
  const floor = new Vector3(lot.x, BASE_FLOOR_Y + LEVEL_H, lot.z - 0.9);
  const desk = deskPosition(2);
  const home = new Vector3(floor.x + desk.x, floor.y, floor.z + desk.z);
  const board = floor.clone().add(new Vector3(3.4, 0, -3.55));
  const routes = gardenRoutes(home, floor, lot, board);
  const point = new Vector3();

  it('walks on the garden path at ground level and can return to an upstairs desk', () => {
    const position = gardenPosition(routes, true, 3);
    const first = placeInGarden(routes, position, point).clone();
    moveInGarden(routes, position, true, 0.04);
    expect(placeInGarden(routes, position, point).distanceTo(first)).toBeGreaterThan(0.01);
    expect(point.y).toBeLessThan(home.y);
    for (let frame = 0; frame < 360; frame++) moveInGarden(routes, position, false, 1 / 30);
    expect(placeInGarden(routes, position, point)).toEqual(home);
  });

  it('reverses a departure before reaching the garden when work arrives', () => {
    const position = gardenPosition(routes, false, 3);
    for (let frame = 0; frame < 45; frame++) moveInGarden(routes, position, true, 1 / 30);
    expect(position.commute).toBeGreaterThan(0);
    expect(position.loop).toBe(0);
    const before = position.commute;
    moveInGarden(routes, position, false, 0.035);
    expect(position.commute).toBeLessThan(before);
    expect(position.commute).toBeGreaterThan(before - 0.2);
  });

  it('traces either side of the loop back to the gate and ends at the desk', () => {
    for (const fraction of [0.2, 0.8]) {
      const position = { commute: routes.commute.length, loop: routes.loop.length * fraction };
      const distance = remainingRecall(routes, position);
      const gate = routes.loop.points[0];
      expect(placeOnRecall(routes, position, 0, point)).toEqual(placeInGarden(routes, position, new Vector3()));
      expect(placeOnRecall(routes, position, distance - routes.commute.length, point)).toEqual(gate);
      expect(placeOnRecall(routes, position, distance, point)).toEqual(home);
    }
    expect(placeOnBoardWalk(routes, routes.board.length, point)).toEqual(board);
  });

  it('keeps the walker on the trail when the scene zooms into a floor', () => {
    const translation = new Vector3(-lot.x, 0, -lot.z);
    const shifted = gardenRoutes(home.clone().add(translation), floor.clone().add(translation), new Vector3(), board.clone().add(translation));
    const position = gardenPosition(routes, true, 3);
    const projected = projectTrip(position, routes, shifted);
    expect(projected.commute).toBe(shifted.commute.length);
    expect(placeInGarden(shifted, projected, point).distanceTo(placeInGarden(routes, position, new Vector3()).add(translation))).toBeLessThan(1e-8);
  });

  it('uses the same idle signal for ACP and terminal agents and recalls only the real owner of a claimed task', () => {
    const machine: MachineModel = { id: 'm', name: 'Machine', os: 'linux', online: true, agentsRunning: 2, lastSeenMs: 1 };
    const agent: AgentTileModel = {
      id: 'm/acp', name: 'Same label', machine: 'Machine', machineId: 'm', workspace: 'folder',
      projectId: 'p', state: 'idle', preview: '', accent: '', terminal: false,
    };
    const fleet = [agent, { ...agent, id: 'm/term', terminal: true }];
    const available = (boards: BoardModel[]) => officePlan([machine], fleet, boards, [])[0]!.floors[0]!.agents
      .filter((entry) => onBreak(entry, true)).map((entry) => entry.id);
    expect(available([])).toEqual(['m/acp', 'm/term']);
    const board: BoardModel = { projectId: 'p', project: 'p', leases: [], folders: [],
      tasks: [{ id: 'p/t1', title: 'Review', status: 'claimed', ownerId: 'm/acp', owner: 'Same label' }] };
    expect(available([board])).toEqual(['m/term']);
    expect(available([{ ...board, tasks: [{ ...board.tasks[0]!, ownerId: 'term' }] }])).toEqual(['m/acp']);
    expect(available([{ ...board, tasks: [{ ...board.tasks[0]!, status: 'done' }] }])).toEqual(['m/acp', 'm/term']);
  });
});
