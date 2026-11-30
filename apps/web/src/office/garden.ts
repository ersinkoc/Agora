import { Vector3 } from 'three';

export const GARDEN_Y = 0.125;
export const GARDEN_Z = 7.72;
export const LIFT_X = -6.62;
export const LIFT_Z = 4.65;

interface Path { points: Vector3[]; ends: number[]; length: number }
export interface GardenRoutes { commute: Path; loop: Path }
export interface GardenPosition { commute: number; loop: number }

function path(points: Vector3[]): Path {
  let total = 0;
  const ends = points.slice(1).map((point, index) => (total += point.distanceTo(points[index]!)));
  return { points, ends, length: total };
}

export function gardenRoutes(home: Vector3, floor: Vector3, lot: Vector3): GardenRoutes {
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
  return { commute, loop };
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
    if (position.loop <= routes.loop.length / 2) {
      position.loop = Math.max(0, position.loop - 3.5 * seconds);
    } else {
      const next = position.loop + 3.5 * seconds;
      position.loop = next >= routes.loop.length ? 0 : next;
    }
  } else {
    position.commute = Math.max(0, position.commute - 4.6 * seconds);
  }
}

export function placeInGarden(routes: GardenRoutes, position: GardenPosition, out: Vector3) {
  const inGarden = position.loop > 0;
  const route = inGarden ? routes.loop : routes.commute;
  const distance = inGarden ? position.loop : position.commute;
  const segment = route.ends.findIndex((end) => end >= distance);
  const from = route.points[segment]!;
  const to = route.points[segment + 1]!;
  const begin = route.ends[segment - 1] ?? 0;
  const length = route.ends[segment]! - begin;
  return out.lerpVectors(from, to, length ? (distance - begin) / length : 0);
}
