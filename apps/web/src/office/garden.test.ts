import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { AGENT_RADIUS, BASE_FLOOR_Y, BOARD_STOP, DESK_STANDING_Z, FLOOR_DOOR, deskPosition, floorObstacles, hasClearance } from './floorPlan';
import { clearSegment } from './navigation';
import { LEVEL_H } from './scenery';
import { GARDEN_DECK_X, GARDEN_Z, LIFT_BRIDGE_END, LIFT_TREE, aheadOnLoop, gardenFurniture, gardenLayout, gardenPosition, gardenRoutes, gardenSlot, gardenStop, inLift, moveInGarden, placeInGarden, placeOnBoardWalk, placeOnRecall, projectTrip, remainingRecall, type LiftUse } from './garden';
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
    const position = gardenPosition(routes, true, 2, 3);
    const first = placeInGarden(routes, position, point).clone();
    moveInGarden(routes, position, true, 0.04);
    expect(placeInGarden(routes, position, point).distanceTo(first)).toBeGreaterThan(0.01);
    expect(point.y).toBeLessThan(home.y);
    for (let frame = 0; frame < 360; frame++) moveInGarden(routes, position, false, 1 / 30);
    expect(placeInGarden(routes, position, point)).toEqual(home);
  });

  it('reverses a departure before reaching the garden when work arrives', () => {
    const position = gardenPosition(routes, false, 2, 3);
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
    const position = gardenPosition(routes, true, 2, 3);
    const projected = projectTrip(position, routes, shifted);
    expect(projected.commute).toBe(shifted.commute.length);
    expect(placeInGarden(shifted, projected, point).distanceTo(placeInGarden(routes, position, new Vector3()).add(translation))).toBeLessThan(1e-8);
  });

  it('keeps waiting walkers outside the lift after a floor layout change', () => {
    const changed = gardenRoutes(floor, lot, 9, 8);
    for (const edge of ['from', 'to'] as const) {
      const waiting = { commute: routes.lift![edge], loop: 0 };
      const projected = projectTrip(waiting, routes, changed);
      expect(projected.commute).toBeCloseTo(changed.lift![edge]);
      expect(inLift(changed, projected)).toBe(false);
    }
  });

  it('connects every visible desk to the lift and board without walking through furniture', () => {
    // The last layout is a full floor with its hot-desk bench (t-6313 step 9).
    for (const [desks, bench] of [...Array.from({ length: 9 }, (_, i) => [i + 1, false] as const), [9, true] as const]) {
      const obstacles = floorObstacles(desks, bench);
      for (let seat = 0; seat < desks; seat++) {
        const { commute, board } = gardenRoutes(floor, lot, desks, seat, undefined, 0, bench);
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

  it('holds a recall at the garden gate while another agent uses the lift', () => {
    const upstairs = gardenRoutes(floor, lot, 3, 0);
    const downstairs = gardenRoutes(floor.clone().add(new Vector3(0, -LEVEL_H, 0.9)), lot, 3, 1);
    const outbound = { commute: upstairs.lift!.from - 0.02, loop: 0 };
    const inbound = { commute: downstairs.lift!.to + 0.02, loop: 0 };
    const lift: LiftUse = { walkers: [] };
    let entered = false;
    for (let frame = 0; frame < 360; frame++) {
      moveInGarden(upstairs, outbound, true, 1 / 30, lift);
      moveInGarden(downstairs, inbound, false, 1 / 30, lift);
      if (inLift(upstairs, outbound)) expect(inbound.commute).toBe(downstairs.lift!.to);
      if (inLift(downstairs, inbound)) entered = true;
      expect(inLift(upstairs, outbound) && inLift(downstairs, inbound)).toBe(false);
    }
    expect(entered).toBe(true);
    expect(inbound.commute).toBe(0);
    expect(lift.rider).toBeUndefined();
  });

  it('spaces three walkers waiting at either end of the lift', () => {
    const { lift: passage } = routes;
    for (const resting of [true, false]) {
      const entrance = resting ? passage!.from : passage!.to;
      const direction = resting ? -1 : 1;
      const walkers = [0.20, 1.25, 2.30].map((gap) => {
        const commute = Math.min(routes.commute.length, entrance + direction * gap);
        const loop = Math.max(0, entrance + direction * gap - routes.commute.length);
        return { gardens: routes, home, resting, trip: { commute, loop } };
      });
      const lift: LiftUse = { rider: { commute: (passage!.from + passage!.to) / 2, loop: 0 }, walkers };
      for (let frame = 0; frame < 60; frame++) {
        for (const walker of walkers) moveInGarden(routes, walker.trip, resting, 1 / 30, lift);
      }
      expect(walkers[0]!.trip.commute).toBeCloseTo(entrance);
      const positions = walkers.map(({ trip }) => remainingRecall(routes, trip));
      expect(Math.abs(positions[0]! - positions[1]!)).toBeGreaterThanOrEqual(0.90);
      expect(Math.abs(positions[1]! - positions[2]!)).toBeGreaterThanOrEqual(0.90);
    }
  });

  it('keeps the garden loop clear of the planter and bench, including its turns', () => {
    const garden = new Vector3(lot.x + GARDEN_DECK_X, 0, lot.z + GARDEN_Z);
    const loop = routes.loop.points.map((point) => point.clone().sub(garden));
    for (let i = 1; i < loop.length; i++) {
      expect(clearSegment(loop[i - 1]!, loop[i]!, gardenFurniture, AGENT_RADIUS)).toBe(true);
    }
  });

  it('spreads a full floor of resting agents around the garden on entry', () => {
    const points = Array.from({ length: 9 }, (_, slot) =>
      placeInGarden(routes, gardenPosition(routes, true, slot, 9), new Vector3()));
    for (let i = 0; i < points.length; i++) {
      for (let j = i + 1; j < points.length; j++) expect(points[i]!.distanceTo(points[j]!)).toBeGreaterThan(0.88);
    }
  });

  it.each([13, 24, 36])('gives %i walkers separate circuits with clearance around their corners', (slots) => {
    const landscape = gardenLayout(slots);
    const center = new Vector3(lot.x + landscape.deck.x, 0, lot.z + landscape.deck.z);
    const gardenWalkers = Array.from({ length: slots }, (_, index) => {
      const stop = gardenSlot(landscape, index, slots);
      const gardens = gardenRoutes(floor, lot, 9, index % 9, landscape, stop.court);
      return { gardens, trip: gardenPosition(gardens, true, stop.slot, stop.slots), point: new Vector3() };
    });
    expect(landscape.courts).toHaveLength(slots <= 24 ? 2 : 3);
    for (const court of landscape.courts.keys()) {
      const { commute, loop, lift } = gardenWalkers.find(({ gardens }) => gardens.court === court)!.gardens;
      const afterLift = commute.ends.indexOf(lift!.to) + 1;
      for (const route of [commute.points.slice(afterLift), loop.points]) {
        const points = route.map((position) => position.clone().sub(center));
        for (const [index, position] of points.entries()) {
          expect(Math.abs(position.x)).toBeLessThan(landscape.deck.width / 2 - 0.21);
          expect(Math.abs(position.z)).toBeLessThan(landscape.deck.depth / 2 - 0.21);
          if (index > 0) {
            const previous = points[index - 1]!;
            expect(clearSegment(previous, position, landscape.obstacles, AGENT_RADIUS),
              `court ${court}, from ${previous.x},${previous.z} to ${position.x},${position.z}`).toBe(true);
          }
        }
      }
    }
    let distance = Infinity;
    for (let frame = 0; frame < 360; frame++) {
      for (const walker of gardenWalkers) {
        moveInGarden(walker.gardens, walker.trip, true, 1 / 30);
        placeInGarden(walker.gardens, walker.trip, walker.point);
      }
      for (let a = 0; a < gardenWalkers.length; a++) {
        for (let b = a + 1; b < gardenWalkers.length; b++) {
          distance = Math.min(distance, gardenWalkers[a]!.point.distanceTo(gardenWalkers[b]!.point));
        }
      }
    }
    expect(distance).toBeGreaterThan(0.80);
  });

  it('keeps recalls on the one-way court path and draws the same route in the recall trail', () => {
    const gardens = gardenRoutes(floor, lot, 3, 0, gardenLayout(36), 0);
    const trip = { commute: gardens.commute.length, loop: gardens.loop.length * 0.18 };
    const before = trip.loop;
    const mark = placeOnRecall(gardens, trip, 0.35, new Vector3());
    expect(remainingRecall(gardens, trip)).toBeCloseTo(gardens.commute.length + gardens.loop.length - before);
    moveInGarden(gardens, trip, false, 0.10);
    expect(trip.loop).toBeCloseTo(before + 0.35);
    expect(placeInGarden(gardens, trip, point).distanceTo(mark)).toBeLessThan(0.00001);
  });

  it('has a recalled walker follow idle traffic without overtaking near the garden gate', () => {
    const gardens = gardenRoutes(floor, lot, 3, 0, gardenLayout(36), 0);
    const { length } = gardens.loop;
    const walker = (loop: number, resting: boolean) => ({
      gardens, home, resting, trip: { commute: gardens.commute.length, loop },
    });
    const lead = walker(length - 0.45, true);
    const recalled = walker(length - 1.43, false);
    const lift: LiftUse = { walkers: [lead, recalled] };
    for (let frame = 0; frame < 60 && recalled.trip.loop > 0; frame++) {
      moveInGarden(gardens, lead.trip, true, 1 / 30, lift);
      moveInGarden(gardens, recalled.trip, false, 1 / 30, lift);
      const gap = (length + lead.trip.loop - recalled.trip.loop) % length;
      expect(gap).toBeGreaterThan(0.87);
    }
    expect(recalled.trip.loop).toBe(0);
  });

  it('maintains a gap on the common promenade even while the lift is free', () => {
    const landscape = gardenLayout(36);
    const west = gardenRoutes(floor, lot, 3, 0, landscape, 0);
    const east = gardenRoutes(floor, lot, 3, 1, landscape, 2);
    const westWalker = { gardens: west, home, resting: false, trip: { commute: west.lift!.to + 0.21, loop: 0 } };
    const eastWalker = { gardens: east, home, resting: false, trip: { commute: east.lift!.to + 1.19, loop: 0 } };
    const lift: LiftUse = { walkers: [westWalker, eastWalker] };
    moveInGarden(east, eastWalker.trip, false, 0.1, lift);
    expect(eastWalker.trip.commute - east.lift!.to).toBeCloseTo(0.21 + 0.91);
    expect(lift.rider).toBeUndefined();
  });

  it('has arrivals wait outside an occupied court gate and enter after it clears', () => {
    const gardens = gardenRoutes(floor, lot, 3, 0, gardenLayout(36), 2);
    const arrival = { gardens, home, resting: true, trip: { commute: gardens.commute.length - 1, loop: 0 } };
    const lead = { gardens, home, resting: true, trip: { commute: gardens.commute.length, loop: 0.25 } };
    const lift: LiftUse = { walkers: [arrival, lead] };
    moveInGarden(gardens, arrival.trip, true, 0.1, lift);
    expect(arrival.trip.commute).toBeCloseTo(gardens.commute.length - 0.91);
    for (let frame = 0; frame < 100; frame++) {
      moveInGarden(gardens, lead.trip, true, 1 / 30, lift);
      moveInGarden(gardens, arrival.trip, true, 1 / 30, lift);
    }
    expect(arrival.trip.commute).toBeCloseTo(gardens.commute.length);
    expect(arrival.trip.loop).toBeGreaterThan(0);
  });

  it('lets a rider leave at a crowded exit without letting the next outbound walker stack up there', () => {
    const landscape = gardenLayout(36);
    const gardens = gardenRoutes(floor, lot, 3, 1, landscape, 0);
    const walker = (commute: number, resting: boolean) => ({ gardens, home, resting, trip: { commute, loop: 0 } });
    const onTerrace = walker(gardens.lift!.to + 0.21, true);
    const exiting = walker(gardens.lift!.to - 0.02, true);
    const waiting = walker(gardens.lift!.from, true);
    const second = walker(gardens.lift!.from - 0.94, true);
    const third = walker(gardens.lift!.from - 1.87, true);
    const recalled = walker(gardens.lift!.to + 0.03, false);
    const lift: LiftUse = { rider: exiting.trip, walkers: [onTerrace, exiting, waiting, second, third, recalled] };
    moveInGarden(gardens, exiting.trip, true, 1 / 30, lift);
    expect(exiting.trip.commute).toBe(gardens.lift!.to);
    expect(lift.rider).toBeUndefined();
    moveInGarden(gardens, waiting.trip, true, 1 / 30, lift);
    expect(waiting.trip.commute).toBe(gardens.lift!.from);
    moveInGarden(gardens, third.trip, true, 1 / 30, lift);
    expect(second.trip.commute - third.trip.commute).toBeCloseTo(0.91);
    moveInGarden(gardens, recalled.trip, false, 1 / 30, lift);
    expect(lift.rider).toBe(recalled.trip);
  });

  it('opens a gap for the final arrival when a court is already nearly full', () => {
    const gardens = gardenRoutes(floor, lot, 3, 0, gardenLayout(36), 0);
    const nearby = Array.from({ length: 11 }, (_, slot) => ({
      gardens, home, resting: true, trip: gardenPosition(gardens, true, slot, 11),
    }));
    const last = { gardens, home, resting: true, trip: { commute: gardens.commute.length - 1, loop: 0 } };
    const lift: LiftUse = { walkers: [...nearby, last] };
    for (let frame = 0; frame < 360; frame++) {
      for (const walker of lift.walkers) moveInGarden(gardens, walker.trip, true, 1 / 30, lift);
    }
    expect(last.trip.commute).toBe(gardens.commute.length);
    expect(last.trip.loop).toBeGreaterThan(0);
  });

  it.each([false, true])('clears a full building through a single lift with mixed directions %s', (mixed) => {
    const slots = 36;
    const landscape = gardenLayout(slots);
    const walkers = Array.from({ length: slots }, (_, index) => {
      const level = Math.floor(index / 9);
      const origin = lot.clone().add(new Vector3(0, BASE_FLOOR_Y + LEVEL_H * level, -level * 0.9));
      const stop = gardenSlot(landscape, index, slots);
      const gardens = gardenRoutes(origin, lot, 9, index % 9, landscape, stop.court);
      const resting = mixed && index % 2 === 0;
      return { gardens, home: gardens.commute.points[0]!, trip: gardenPosition(gardens, !resting, stop.slot, stop.slots), resting };
    });
    const lift: LiftUse = { walkers };
    const arrived = ({ gardens, trip, resting }: typeof walkers[number]) =>
      resting ? trip.commute === gardens.commute.length && trip.loop > 0 : !trip.commute && !trip.loop;
    let mostRiders = 0;
    for (let frame = 0; frame < 4800; frame++) {
      for (const walker of walkers) moveInGarden(walker.gardens, walker.trip, walker.resting, 1 / 30, lift);
      mostRiders = Math.max(mostRiders, walkers.filter(({ gardens, trip }) => inLift(gardens, trip)).length);
      if (walkers.every(arrived)) break;
    }
    expect(mostRiders).toBe(1);
    expect(walkers.every(arrived)).toBe(true);
  });

  it('keeps the walker on the path when an expanded garden shrinks', () => {
    const expanded = gardenRoutes(floor, lot, 3, 2, gardenLayout(36), 2);
    const atRest = { commute: expanded.commute.length, loop: expanded.loop.length * 0.83 };
    const projected = projectTrip(atRest, expanded, routes);
    expect(projected.commute).toBe(routes.commute.length);
    expect(projected.loop).toBeCloseTo(routes.loop.length * 0.83);
    expect(placeInGarden(routes, projected, point).y).toBeLessThan(floor.y);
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

describe('a resting agent stands still once its walk out is over (t-6313 step 5)', () => {
  const lot = new Vector3(12, 0, 7);
  const floor = new Vector3(lot.x, BASE_FLOOR_Y + LEVEL_H, lot.z - 0.9);
  const routes = gardenRoutes(floor, lot, 3, 2);
  const point = new Vector3();
  const length = routes.loop.length;

  it('gives the first arrival the farthest free spot and each later one the next, so nobody passes one who stands', () => {
    const arrival = { commute: routes.commute.length, loop: 0 };
    const first = gardenStop(routes, arrival, 3, []);
    const second = gardenStop(routes, arrival, 3, [first]);
    const third = gardenStop(routes, arrival, 3, [first, second]);
    expect([first, second, third]).toEqual([2.5 / 3 * length, 1.5 / 3 * length, 0.5 / 3 * length]);
    // One already on the loop (a rebuilt floor) takes the nearest free spot ahead, not a lap away.
    expect(gardenStop(routes, { commute: routes.commute.length, loop: 0.6 / 3 * length }, 3, [first])).toBeCloseTo(1.5 / 3 * length);
  });

  it('walks out, along the loop to its stop and no farther, and strolls on without one', () => {
    const position = { commute: 0, loop: 0 } as { commute: number; loop: number; stop?: number };
    for (let frame = 0; frame < 30 * 60 && position.commute < routes.commute.length; frame++) moveInGarden(routes, position, true, 1 / 30);
    expect(position.commute).toBe(routes.commute.length);
    position.stop = gardenStop(routes, position, 3, []);
    for (let frame = 0; frame < 30 * 60; frame++) moveInGarden(routes, position, true, 1 / 30);
    expect(position.loop).toBeCloseTo(position.stop);
    const standing = placeInGarden(routes, position, point).clone();
    for (let frame = 0; frame < 300; frame++) moveInGarden(routes, position, true, 1 / 30);
    expect(placeInGarden(routes, position, point)).toEqual(standing);
    position.stop = undefined;
    moveInGarden(routes, position, true, 0.1);
    expect(placeInGarden(routes, position, point).distanceTo(standing)).toBeGreaterThan(0.05);
  });

  it('measures how far ahead a spot is along the loop, a hair behind counting as there', () => {
    expect(aheadOnLoop(routes, 1, 3)).toBeCloseTo(2);
    expect(aheadOnLoop(routes, 3, 1)).toBeCloseTo(length - 2);
    expect(aheadOnLoop(routes, 2 + 0.00001, 2)).toBe(0);
  });
});
