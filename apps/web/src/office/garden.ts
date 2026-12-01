import { Vector3 } from 'three';

export const GARDEN_Y = 0.125;
export const GARDEN_Z = 7.72;
export const GARDEN_DECK_X = -3.14;
export const GARDEN_DECK_W = 5.14;
export const GARDEN_DECK_D = 2.49;
export const LIFT_X = -6.62;
export const LIFT_Z = 4.65;

interface Path { points: Vector3[]; ends: number[]; length: number }
export interface GardenRoutes { commute: Path; loop: Path; board: Path }
export interface GardenPosition { commute: number; loop: number }

function path(points: Vector3[]): Path {
  let total = 0;
  const ends = points.slice(1).map((point, index) => (total += point.distanceTo(points[index]!)));
  return { points, ends, length: total };
}

export function gardenRoutes(home: Vector3, floor: Vector3, lot: Vector3, board: Vector3): GardenRoutes {
  const x = lot.x;
  const z = lot.z;
  const stair = x + LIFT_X;
  const opening = z + LIFT_Z;
  const aisle = x + 0.93;
  const door = floor.z + 4.55;
  const exit = new Vector3(x - 5.18, GARDEN_Y, z + GARDEN_Z);
  const commute = path([
    home,
    new Vector3(home.x, home.y, home.z + 0.74),
    new Vector3(aisle, home.y, home.z + 0.74),
    new Vector3(aisle, home.y, door),
    new Vector3(stair, home.y, door),
    new Vector3(stair, home.y, opening),
    new Vector3(stair, GARDEN_Y, opening),
    new Vector3(x - 5.64, GARDEN_Y, z + 6.2),
    exit,
  ]);
  const loop = path([
    exit,
    new Vector3(x - 4.73, GARDEN_Y, z + 8.29),
    new Vector3(x - 1.48, GARDEN_Y, z + 8.29),
    new Vector3(x - 1.10, GARDEN_Y, z + GARDEN_Z),
    new Vector3(x - 1.48, GARDEN_Y, z + 7.15),
    new Vector3(x - 4.73, GARDEN_Y, z + 7.15),
    exit,
  ]);
  const toBoard = path([
    home,
    commute.points[1]!,
    commute.points[2]!,
    new Vector3(aisle, home.y, board.z),
    board,
  ]);
  return { commute, loop, board: toBoard };
}

export function gardenPosition(routes: GardenRoutes, resting: boolean, seat: number): GardenPosition {
  return resting ? { commute: routes.commute.length, loop: ((seat * 0.271) % 1) * routes.loop.length }
    : { commute: 0, loop: 0 };
}

/** A trip can reverse mid-way. A return from the path around the garden first takes the nearest way back to its gate. */
export function moveInGarden(routes: GardenRoutes, position: GardenPosition, resting: boolean, seconds: number) {
  if (resting) {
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
    return atDistance(routes.loop, along, out);
  }
  return atDistance(routes.commute, Math.max(0, position.commute - (distance - around)), out);
}

export function placeInGarden(routes: GardenRoutes, position: GardenPosition, out: Vector3) {
  return position.loop > 0 ? atDistance(routes.loop, position.loop, out) : atDistance(routes.commute, position.commute, out);
}

export function placeOnBoardWalk(routes: GardenRoutes, distance: number, out: Vector3) {
  return atDistance(routes.board, distance, out);
}

export function projectTrip(position: GardenPosition, oldRoutes: GardenRoutes, newRoutes: GardenRoutes): GardenPosition {
  return { commute: position.commute / oldRoutes.commute.length * newRoutes.commute.length, loop: position.loop };
}

function atDistance(route: Path, distance: number, out: Vector3) {
  const segment = distance >= route.length ? route.ends.length - 1 : route.ends.findIndex((end) => end >= distance);
  const from = route.points[segment]!;
  const to = route.points[segment + 1]!;
  const begin = route.ends[segment - 1] ?? 0;
  const length = route.ends[segment]! - begin;
  return out.lerpVectors(from, to, length ? (distance - begin) / length : 0);
}
