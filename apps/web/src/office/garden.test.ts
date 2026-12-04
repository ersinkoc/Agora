import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { AGENT_RADIUS, BASE_FLOOR_Y, BOARD_STOP, DESK_STANDING_Z, FLOOR_DOOR, deskPosition, floorObstacles, hasClearance } from './floorPlan';
import { clearSegment } from './navigation';
import { LEVEL_H } from './scenery';
import { GARDEN_PLANTS, GARDEN_Z, LIFT_BRIDGE_END, LIFT_TREE, gardenPosition, gardenRoutes, moveInGarden, placeInGarden, placeOnBoardWalk, placeOnRecall, projectTrip, remainingRecall } from './garden';
import type { AgentTileModel } from '../model';
import type { BoardModel, MachineModel } from '../net/view';
import { officePlan, onBreak } from './model';

describe('the garden', () => {
  const lot = new Vector3(12, 0, 7);
  const floor = new Vector3(lot.x, BASE_FLOOR_Y + LEVEL_H, lot.z - 0.9);
  const desk = deskPosition(2);
  const home = new Vector3(floor.x + desk.x, floor.y, floor.z + desk.z + DESK_STANDING_Z);
  const board = floor.clone().add(new Vector3(BOARD_STOP.x, 0, BOARD_STOP.z));
  const routes = gardenRoutes(floor, lot, 3, 2);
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
      expect(placeOnRecall(routes, position, distance - routes.commute.length, point).distanceTo(gate!)).toBeLessThan(1e-8);
      expect(placeOnRecall(routes, position, distance, point).distanceTo(home)).toBeLessThan(1e-8);
    }
    expect(placeOnBoardWalk(routes, routes.board.length, point)).toEqual(board);
  });

  it('keeps the walker on the trail when the scene zooms into a floor', () => {
    const translation = new Vector3(-lot.x, 0, -lot.z);
    const shifted = gardenRoutes(floor.clone().add(translation), new Vector3(), 3, 2);
    const position = gardenPosition(routes, true, 3);
    const projected = projectTrip(position, routes, shifted);
    expect(projected.commute).toBe(shifted.commute.length);
    expect(placeInGarden(shifted, projected, point).distanceTo(placeInGarden(routes, position, new Vector3()).add(translation))).toBeLessThan(1e-8);
  });

  it('connects every visible desk to the lift and board without walking through furniture', () => {
    for (let desks = 1; desks <= 9; desks++) {
      const obstacles = floorObstacles(desks);
      for (let seat = 0; seat < desks; seat++) {
        const { commute, board } = gardenRoutes(floor, lot, desks, seat);
        const door = commute.points.findIndex((point) =>
          Math.abs(point.x - floor.x - FLOOR_DOOR.x) < 1e-8 && Math.abs(point.z - floor.z - FLOOR_DOOR.z) < 1e-8);
        expect(door, `lift for seat ${seat + 1} of ${desks}`).toBeGreaterThan(0);
        expect(board.length, `board for seat ${seat + 1} of ${desks}`).toBeGreaterThan(0);
        for (const route of [commute.points.slice(0, door + 1), board.points]) {
          const local = route.map((point) => point.clone().sub(floor));
          for (const [index, point] of local.entries()) {
            expect(hasClearance(point.x, point.z, obstacles, AGENT_RADIUS)).toBe(true);
            if (index > 0) expect(clearSegment(local[index - 1]!, point, obstacles, AGENT_RADIUS)).toBe(true);
          }
        }
      }
    }
  });

  it('descends clear of lower landings and goes around the tree outside the lift', () => {
    const { points } = routes.commute;
    const descent = points.findIndex((point, index) => index > 0 && point.y < points[index - 1]!.y);
    expect(points[descent]!.z - lot.z - LIFT_BRIDGE_END).toBeGreaterThan(AGENT_RADIUS);
    const { x, z, scale } = LIFT_TREE;
    const tree = { x, z, width: 1.10 * scale, depth: 1.05 * scale };
    const outside = points.slice(descent).map((point) => point.clone().sub(lot));
    for (let i = 1; i < outside.length; i++) {
      expect(clearSegment(outside[i - 1]!, outside[i]!, [tree], AGENT_RADIUS)).toBe(true);
    }
  });

  it('keeps the garden loop clear of the planter and bench, including its turns', () => {
    const furniture = [
      { x: -3.14, z: 0, width: 2.89, depth: 0.77 },
      ...GARDEN_PLANTS.map(({ x, scale }) => ({ x, z: 0, width: 1.10 * scale, depth: 1.05 * scale })),
    ];
    const garden = new Vector3(lot.x, 0, lot.z + GARDEN_Z);
    const loop = routes.loop.points.map((point) => point.clone().sub(garden));
    for (let i = 1; i < loop.length; i++) {
      expect(clearSegment(loop[i - 1]!, loop[i]!, furniture, AGENT_RADIUS)).toBe(true);
    }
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
