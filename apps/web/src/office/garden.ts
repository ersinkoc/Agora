import { Vector3 } from 'three';
import { AGENT_RADIUS, BOARD_STOP, DESK_STANDING_Z, FLOOR_DOOR, deskPosition, type FloorPoint } from './floorPlan';
import { floorNavigation, measureRoute, placeOnRoute, type MeasuredRoute } from './navigation';

export const GARDEN_Y = 0.125;
export const GARDEN_Z = 7.72;
export const GARDEN_DECK_X = -3.14;
export const GARDEN_DECK_W = 5.14;
export const GARDEN_DECK_D = 2.49;
export const LIFT_X = -6.62;
export const LIFT_Z = 5.48;
export const LIFT_BRIDGE_END = LIFT_Z - AGENT_RADIUS - 0.045;
export const GARDEN_PLANTS = [{ x: -4.32, scale: 0.89 }, { x: -1.97, scale: 0.83 }];
export const GARDEN_PATH_OFFSET = 0.93;
export const LIFT_TREE = { x: -7.94, z: 5.85, scale: 1.45 };

export interface GardenRoutes { commute: MeasuredRoute; loop: MeasuredRoute; board: MeasuredRoute }
export interface GardenPosition { commute: number; loop: number }

const seatRoutes = new Map<string, { home: FloorPoint; door?: FloorPoint[]; board?: FloorPoint[] }>();

function routesForSeat(desks: number, seat: number) {
  const key = `${desks}:${seat}`;
  let paths = seatRoutes.get(key);
  if (!paths) {
    const { x, z } = deskPosition(seat);
    const home = { x, z: z + DESK_STANDING_Z };
    const route = floorNavigation(desks, AGENT_RADIUS);
    paths = { home, door: route(home, FLOOR_DOOR), board: route(home, BOARD_STOP) };
    seatRoutes.set(key, paths);
  }
  return paths;
}

export function gardenRoutes(floor: Vector3, lot: Vector3, desks: number, seat: number): GardenRoutes {
  const x = lot.x;
  const z = lot.z;
  const stair = x + LIFT_X;
  const opening = z + LIFT_Z;
  const door = floor.z + FLOOR_DOOR.z;
  const exit = new Vector3(x - 5.32, GARDEN_Y, z + GARDEN_Z);
  const local = routesForSeat(desks, seat);
  const toWorld = (point: FloorPoint) => new Vector3(point.x + floor.x, floor.y, point.z + floor.z);
  const home = toWorld(local.home);
  const toDoor = local.door;
  const commute = measureRoute(toDoor ? [
    home, ...toDoor.slice(1).map(toWorld),
    new Vector3(stair, home.y, door),
    new Vector3(stair, home.y, opening),
    new Vector3(stair, GARDEN_Y, opening),
    new Vector3(stair, GARDEN_Y, z + 6.08),
    new Vector3(x - 5.64, GARDEN_Y, z + 6.57),
    exit,
  ] : [home, home]);
  const loopSide = (dx: number, side: number) =>
    new Vector3(x + dx, GARDEN_Y, z + GARDEN_Z + side * GARDEN_PATH_OFFSET);
  const loop = measureRoute([
    exit,
    loopSide(-5.32, 1),
    loopSide(-0.98, 1),
    new Vector3(x - 0.98, GARDEN_Y, z + GARDEN_Z),
    loopSide(-0.98, -1),
    loopSide(-5.32, -1),
    exit,
  ]);
  const toBoard = measureRoute(local.board?.map(toWorld) ?? [home, home]);
  return { commute, loop, board: toBoard };
}

export function gardenPosition(routes: GardenRoutes, resting: boolean, seat: number): GardenPosition {
  return resting && routes.commute.length > 0 ? { commute: routes.commute.length, loop: ((seat * 0.271) % 1) * routes.loop.length }
    : { commute: 0, loop: 0 };
}

/** A trip can reverse mid-way. A return from the path around the garden first takes the nearest way back to its gate. */
export function moveInGarden(routes: GardenRoutes, position: GardenPosition, resting: boolean, seconds: number) {
  if (resting && routes.commute.length > 0) {
    if (position.commute < routes.commute.length) {
      position.commute = Math.min(routes.commute.length, position.commute + 3.1 * seconds);
    } else {
      position.loop = (position.loop + 1.14 * seconds) % routes.loop.length;
    }
  } else if (position.loop > 0) {
    backToGate(routes, position, 3.5 * seconds);
  } else {
    position.commute = Math.max(0, position.commute - 4.6 * seconds);
  }
}

function backToGate(routes: GardenRoutes, position: GardenPosition, distance: number) {
  const { length } = routes.loop;
  if (position.loop <= length / 2) position.loop = Math.max(0, position.loop - distance);
  else position.loop = position.loop + distance < length ? position.loop + distance : 0;
}

export function remainingRecall(routes: GardenRoutes, position: GardenPosition) {
  return Math.min(position.loop, routes.loop.length - position.loop) + position.commute;
}

/** Sample the remaining return by distance, keeping corners and the path through the lift. */
export function placeOnRecall(routes: GardenRoutes, position: GardenPosition, distance: number, out: Vector3) {
  const around = Math.min(position.loop, routes.loop.length - position.loop);
  if (distance < around) {
    const along = position.loop <= routes.loop.length / 2 ? position.loop - distance : position.loop + distance;
    return placeOnRoute(routes.loop, along, out);
  }
  return placeOnRoute(routes.commute, Math.max(0, position.commute - (distance - around)), out);
}

export function placeInGarden(routes: GardenRoutes, position: GardenPosition, out: Vector3) {
  return position.loop > 0 ? placeOnRoute(routes.loop, position.loop, out) : placeOnRoute(routes.commute, position.commute, out);
}

export function placeOnBoardWalk(routes: GardenRoutes, distance: number, out: Vector3) {
  return placeOnRoute(routes.board, distance, out);
}

export function projectTrip(position: GardenPosition, oldRoutes: GardenRoutes, newRoutes: GardenRoutes): GardenPosition {
  if (!oldRoutes.commute.length || !newRoutes.commute.length) return { commute: 0, loop: 0 };
  return { commute: position.commute / oldRoutes.commute.length * newRoutes.commute.length, loop: position.loop };
}
