import { Vector3 } from 'three';
import { AGENT_RADIUS, BOARD_STOP, DESK_STANDING_Z, FLOOR_DOOR, deskPosition, type FloorPoint, type WalkObstacle } from './floorPlan';
import { LIFT_GROUND_LANDING_OFFSET, LIFT_LANDING_TOP, type LiftCabin, type LiftPath } from './lift';
import { floorNavigation, measureRoute, placeOnRoute, type MeasuredRoute } from './navigation';

export const GARDEN_Y = 0.125;
export const GARDEN_Z = 7.72;
export const GARDEN_DECK_X = -3.14;
export const GARDEN_DECK_W = 5.64;
export const GARDEN_DECK_D = 3.12;
export const LIFT_X = -6.62;
export const LIFT_Z = 5.60;
export const LIFT_BRIDGE_END = LIFT_Z - AGENT_RADIUS - 0.045;
export const GARDEN_PLANTS = [{ x: -4.32, scale: 0.89 }, { x: -1.97, scale: 0.83 }];
export const GARDEN_PATH_OFFSET = 1.10;
export const GARDEN_BED = { x: GARDEN_DECK_X, z: 0, width: 2.89, depth: 0.77 };
// The deck's local origin is its center, while the planted trees are placed relative to the lot.
export const gardenFurniture = [
  { ...GARDEN_BED, x: 0 },
  ...GARDEN_PLANTS.map(({ x, scale }) => ({ x: x - GARDEN_DECK_X, z: 0, width: 1.10 * scale, depth: 1.05 * scale })),
];
export const LIFT_TREE = { x: -7.94, z: 5.85, scale: 1.45 };

const WALKERS_PER_COURT = 12;
const PROMENADE_Z = 6.13;
export const EAST_TREE = { x: 6.87, z: 5.50, scale: 1.20 };

export interface GardenCourt {
  x: number;
  z: number;
  halfWidth: number;
  halfDepth: number;
  centerpiece: 'orchard' | 'flowerbed' | 'fountain';
}

export interface GardenLayout {
  deck: WalkObstacle;
  courts: readonly GardenCourt[];
  obstacles: readonly WalkObstacle[];
}

const smallGarden: GardenLayout = {
  deck: { x: GARDEN_DECK_X, z: GARDEN_Z, width: GARDEN_DECK_W, depth: GARDEN_DECK_D },
  courts: [],
  obstacles: gardenFurniture,
};

export function courtFurniture(court: GardenCourt): WalkObstacle {
  return { x: court.x, z: court.z, width: 1.80, depth: 0.76 };
}

function withCourts(courts: readonly GardenCourt[]): GardenLayout {
  const deck = { x: 0, z: 7.72, width: 12.52, depth: 4.12 };
  const obstacles = [
    ...courts.map(courtFurniture),
    ...[LIFT_TREE, EAST_TREE].map(({ x, z, scale }) => ({ x, z, width: scale * 1.10, depth: scale * 1.05 })),
  ].map((item) => ({ ...item, x: item.x - deck.x, z: item.z - deck.z }));
  return { deck, courts, obstacles };
}

const court = (x: number, halfWidth: number, centerpiece: GardenCourt['centerpiece']): GardenCourt =>
  ({ x, z: 8.04, halfWidth, halfDepth: 1.45, centerpiece });
const doubleGarden = withCourts([court(-3.23, 2.15, 'orchard'), court(3.21, 2.15, 'fountain')]);
const tripleGarden = withCourts([court(-4.00, 1.62, 'orchard'), court(0.18, 1.62, 'flowerbed'), court(4.36, 1.62, 'fountain')]);

export function gardenLayout(seats: number): GardenLayout {
  if (seats <= WALKERS_PER_COURT) return smallGarden;
  return seats <= WALKERS_PER_COURT * 2 ? doubleGarden : tripleGarden;
}

export function gardenSlot(layout: GardenLayout, seat: number, seats: number) {
  const count = Math.max(1, layout.courts.length);
  const court = seat % count;
  return { court, slot: Math.floor(seat / count), slots: Math.ceil((seats - court) / count) };
}

function gardenCircuit(lot: Vector3, layout: GardenLayout, index: number) {
  const point = (x: number, z: number) => new Vector3(lot.x + x, GARDEN_Y, lot.z + z);
  const court = layout.courts[index];
  if (!court) {
    const gate = point(-5.32, GARDEN_Z);
    return {
      approach: point(-5.64, 6.57),
      promenade: undefined,
      path: [gate],
      loop: measureRoute([
        gate, point(-5.32, GARDEN_Z + GARDEN_PATH_OFFSET), point(-0.98, GARDEN_Z + GARDEN_PATH_OFFSET),
        point(-0.98, GARDEN_Z), point(-0.98, GARDEN_Z - GARDEN_PATH_OFFSET),
        point(-5.32, GARDEN_Z - GARDEN_PATH_OFFSET), gate,
      ]),
    };
  }
  const { x, z, halfWidth: w, halfDepth: d } = court;
  const gate = point(x, z - d);
  const corner = 0.49;
  return {
    approach: point(-5.64, PROMENADE_Z),
    promenade: x + 5.64,
    path: [point(x, PROMENADE_Z), gate],
    loop: measureRoute([
      gate, point(x + w - corner, z - d), point(x + w, z - d + corner),
      point(x + w, z + d - corner), point(x + w - corner, z + d), point(x - w + corner, z + d),
      point(x - w, z + d - corner), point(x - w, z - d + corner), point(x - w + corner, z - d), gate,
    ]),
  };
}

export interface GardenRoutes {
  commute: MeasuredRoute;
  loop: MeasuredRoute;
  board: MeasuredRoute;
  court: number;
  promenade?: number;
  lift?: LiftPath;
}
/** `stop` (t-6313 step 5): where on the loop a resting walker ends its walk and stands still; without one it strolls on. */
export interface GardenPosition { commute: number; loop: number; stop?: number }
interface LiftWalker { gardens: GardenRoutes; trip: GardenPosition; resting: boolean; home: Vector3 }
export interface LiftUse { rider?: GardenPosition; walkers: LiftWalker[]; cabin?: LiftCabin }
const LIFT_QUEUE_GAP = 0.91;
const COURT_FOLLOW_GAP = 0.88;
const GATE_EPSILON = 0.00001;

const seatRoutes = new Map<string, { home: FloorPoint; door?: FloorPoint[]; board?: FloorPoint[] }>();

function routesForSeat(desks: number, seat: number, bench: boolean) {
  const key = `${desks}:${seat}:${bench}`;
  let paths = seatRoutes.get(key);
  if (!paths) {
    const { x, z } = deskPosition(seat);
    const home = { x, z: z + DESK_STANDING_Z };
    const route = floorNavigation(desks, AGENT_RADIUS, bench);
    paths = { home, door: route(home, FLOOR_DOOR), board: route(home, BOARD_STOP) };
    seatRoutes.set(key, paths);
  }
  return paths;
}

/** `bench`: the floor has a hot-desk bench in its meeting corner (t-6313 step 9). */
export function gardenRoutes(floor: Vector3, lot: Vector3, desks: number, seat: number, layout = smallGarden, court = 0, bench = false): GardenRoutes {
  const x = lot.x;
  const z = lot.z;
  const stair = x + LIFT_X;
  const opening = z + LIFT_Z;
  const door = floor.z + FLOOR_DOOR.z;
  const circuit = gardenCircuit(lot, layout, court);
  const local = routesForSeat(desks, seat, bench);
  const toWorld = (point: FloorPoint) => new Vector3(point.x + floor.x, floor.y, point.z + floor.z);
  const home = toWorld(local.home);
  const toDoor = local.door;
  const commute = measureRoute(toDoor ? [
    home, ...toDoor.slice(1).map(toWorld),
    new Vector3(stair, home.y, door),
    new Vector3(stair, home.y, opening),
    new Vector3(stair, GARDEN_Y, opening),
    new Vector3(stair, GARDEN_Y, opening + LIFT_GROUND_LANDING_OFFSET + 0.08),
    circuit.approach,
    ...circuit.path,
  ] : [home, home]);
  const board = measureRoute(local.board?.map(toWorld) ?? [home, home]);
  const lift = toDoor ? {
    from: commute.ends[toDoor.length - 2]!, to: commute.ends[toDoor.length + 3]!,
    landingAt: commute.ends[toDoor.length - 1]!,
    boardAt: commute.ends[toDoor.length]!, groundAt: commute.ends[toDoor.length + 1]!,
    upper: home.y + LIFT_LANDING_TOP, ground: GARDEN_Y,
  } : undefined;
  return { commute, loop: circuit.loop, board, court, promenade: circuit.promenade, lift };
}

export function gardenPosition(routes: GardenRoutes, resting: boolean, slot: number, slots: number): GardenPosition {
  return resting && routes.commute.length > 0 ? { commute: routes.commute.length, loop: (slot + 0.5) / slots * routes.loop.length }
    : { commute: 0, loop: 0 };
}

export function inLift(routes: GardenRoutes, position: GardenPosition) {
  return !!routes.lift && position.commute > routes.lift.from && position.commute < routes.lift.to;
}

function liftQueueDistance(lift: LiftUse, routes: GardenRoutes, position: GardenPosition, distance: number, outward: boolean) {
  const edge = outward ? routes.lift!.from : routes.lift!.to;
  const direction = outward ? -1 : 1;
  const waiting = (position.commute - edge) * direction;
  const floor = routes.commute.points[0]!.y;
  let gap = Math.max(0, (distance - edge) * direction);
  for (const walker of lift.walkers) {
    if (walker.trip === position || walker.resting !== outward || walker.trip.loop > 0 ||
        !walker.gardens.lift || (outward && walker.home.y !== floor)) continue;
    const otherEdge = outward ? walker.gardens.lift.from : walker.gardens.lift.to;
    const ahead = (walker.trip.commute - otherEdge) * direction;
    if (ahead >= 0 && ahead < waiting) gap = Math.max(gap, ahead + LIFT_QUEUE_GAP);
  }
  return edge + direction * Math.min(waiting, gap);
}

/**
 * Distance along the court connector is measured from the lift, so walkers from
 * different courts can queue behind one another on its common section.
 */
function followPromenade(lift: LiftUse, routes: GardenRoutes, position: GardenPosition, distance: number) {
  const edge = routes.lift!.to;
  if (routes.promenade === undefined || Math.max(position.commute, distance) < edge) return distance;
  const outward = distance > position.commute;
  const direction = outward ? 1 : -1;
  const current = position.commute - edge;
  let step = Math.abs(distance - position.commute);
  let beforeSelf = true;
  for (const walker of lift.walkers) {
    if (walker.trip === position) {
      beforeSelf = false;
      continue;
    }
    const other = walker.gardens;
    if (walker.resting !== outward || walker.trip.loop > 0 || !other.lift || other.promenade === undefined ||
        walker.trip.commute < other.lift.to) continue;
    const ahead = walker.trip.commute - other.lift.to;
    if (other.court !== routes.court && Math.max(current, ahead) > Math.min(routes.promenade, other.promenade) + LIFT_QUEUE_GAP) continue;
    const gap = (ahead - current) * direction;
    if (gap > 0 || (gap === 0 && beforeSelf)) step = Math.min(step, Math.max(0, gap - LIFT_QUEUE_GAP));
  }
  return position.commute + direction * step;
}

function waitForCourt(lift: LiftUse, routes: GardenRoutes, position: GardenPosition, distance: number) {
  if (routes.promenade === undefined || distance <= position.commute || distance < routes.commute.length - LIFT_QUEUE_GAP) return distance;
  for (const walker of lift.walkers) {
    if (walker.trip === position || walker.gardens.court !== routes.court || walker.trip.commute < walker.gardens.commute.length) continue;
    const along = walker.trip.loop;
    if (Math.min(along, routes.loop.length - along) < LIFT_QUEUE_GAP - GATE_EPSILON) {
      return Math.max(position.commute, routes.commute.length - LIFT_QUEUE_GAP);
    }
  }
  return distance;
}

function roomAroundCourt(lift: LiftUse | undefined, routes: GardenRoutes, position: GardenPosition, recalling = false) {
  if (!lift) return Infinity;
  const length = routes.loop.length;
  const toGate = length - position.loop;
  let room = Infinity;
  let beforeSelf = true;
  for (const walker of lift.walkers) {
    if (walker.trip === position) {
      beforeSelf = false;
      continue;
    }
    const other = walker.gardens;
    if (other.court !== routes.court) continue;
    const beforeGate = other.commute.length - walker.trip.commute;
    if (beforeGate > 0) {
      if (walker.resting && beforeGate <= LIFT_QUEUE_GAP + GATE_EPSILON &&
          toGate >= LIFT_QUEUE_GAP - GATE_EPSILON) {
        // Clear the gate for an arrival. Walkers already inside its buffer keep going.
        room = Math.min(room, Math.max(0, toGate - LIFT_QUEUE_GAP));
      } else if (recalling && !walker.resting && other.lift && walker.trip.commute >= other.lift.to) {
        room = Math.min(room, Math.max(0, toGate + beforeGate - LIFT_QUEUE_GAP));
      }
      continue;
    }
    const forward = walker.trip.loop - position.loop;
    const gap = forward < 0 ? length + forward : forward;
    if (gap > 0 || beforeSelf) room = Math.min(room, Math.max(0, gap - COURT_FOLLOW_GAP));
  }
  return room;
}

function terraceExitOccupied(lift: LiftUse) {
  for (const { gardens, resting, trip } of lift.walkers) {
    if (!resting || trip.loop > 0 || !gardens.lift) continue;
    const pastExit = trip.commute - gardens.lift.to;
    if (pastExit >= 0 && pastExit < LIFT_QUEUE_GAP - GATE_EPSILON) return true;
  }
  return false;
}

function advanceCommute(routes: GardenRoutes, position: GardenPosition, distance: number, seconds: number, lift: LiftUse | undefined) {
  if (lift && routes.lift) {
    const { from, to } = routes.lift;
    const before = position.commute;
    const liftOccupied = lift.rider && lift.rider !== position;
    // Leave the lift free for recalls until its terrace exit has room for another arrival.
    const arrivalWaiting = !lift.rider && routes.promenade !== undefined && before <= from &&
      distance > before && terraceExitOccupied(lift);
    if (liftOccupied || arrivalWaiting) {
      if (before <= from && distance > before) distance = liftQueueDistance(lift, routes, position, distance, true);
      else if (before >= to && distance < before) distance = liftQueueDistance(lift, routes, position, distance, false);
    }
    if (distance !== before) {
      // Release the lift before queuing on the terrace. A recall may need
      // the lift before it can clear the gate for this rider's arrival.
      const leavingLift = lift.rider === position && before < to && distance >= to;
      distance = followPromenade(lift, routes, position, distance);
      if (leavingLift) distance = Math.max(to, distance);
      distance = waitForCourt(lift, routes, position, distance);
      const entering = !lift.rider && distance > from && distance < to;
      if (lift.cabin && (lift.rider === position || entering)) {
        distance = lift.cabin.advance(routes.lift, before, distance, seconds);
      }
    }
    position.commute = distance;
    if (inLift(routes, position)) lift.rider ??= position;
    else if (lift.rider === position && before !== distance) lift.rider = undefined;
    return;
  }
  position.commute = distance;
}

/** A commute can reverse mid-way. Expanded courts keep everyone moving in the same direction. */
export function moveInGarden(routes: GardenRoutes, position: GardenPosition, resting: boolean, seconds: number, lift?: LiftUse) {
  if (resting && routes.commute.length > 0) {
    if (position.commute < routes.commute.length) {
      advanceCommute(routes, position, Math.min(routes.commute.length, position.commute + 3.1 * seconds), seconds, lift);
    } else {
      let step = routes.promenade === undefined ? 1.14 * seconds : Math.min(1.14 * seconds, roomAroundCourt(lift, routes, position));
      if (position.stop !== undefined) step = Math.min(step, aheadOnLoop(routes, position.loop, position.stop));
      position.loop = (position.loop + step) % routes.loop.length;
    }
  } else if (position.loop > 0) {
    backToGate(routes, position, 3.5 * seconds, lift);
  } else {
    advanceCommute(routes, position, Math.max(0, position.commute - 4.6 * seconds), seconds, lift);
  }
}

/** How far forward along the loop `to` lies from `from`; a hair past it counts as there, not a lap away. */
export function aheadOnLoop(routes: GardenRoutes, from: number, to: number) {
  const { length } = routes.loop;
  const ahead = (((to - from) % length) + length) % length;
  return ahead > length - 0.0001 ? 0 : ahead;
}

/** The stop a resting walker arriving in its court takes (t-6313 step 5): of the `slots` evenly spread spots, the farthest along the
 *  loop that no one else holds, so a later arrival never has to pass one who already stands; one already on the loop takes the
 *  nearest free spot ahead. */
export function gardenStop(routes: GardenRoutes, position: GardenPosition, slots: number, taken: readonly number[]) {
  const { length } = routes.loop;
  const count = Math.max(1, slots);
  const spot = (index: number) => (index + 0.5) / count * length;
  const held = (index: number) => taken.some((other) => Math.abs(other - spot(index)) < 0.0001);
  let best: number | undefined;
  for (let index = count - 1; index >= 0; index--) {
    if (held(index)) continue;
    if (position.loop <= 0.0001) return spot(index);
    if (best === undefined || aheadOnLoop(routes, position.loop, spot(index)) < aheadOnLoop(routes, position.loop, best)) best = spot(index);
  }
  return best ?? position.loop;
}

function backToGate(routes: GardenRoutes, position: GardenPosition, distance: number, lift: LiftUse | undefined) {
  const { length } = routes.loop;
  if (routes.promenade !== undefined) {
    const remaining = length - position.loop;
    const step = Math.min(distance, remaining, roomAroundCourt(lift, routes, position, true));
    position.loop = step >= remaining ? 0 : position.loop + step;
    return;
  }
  const backwards = position.loop <= length / 2;
  const remaining = backwards ? position.loop : length - position.loop;
  // Extend the lift queue around the bend when its short garden approach fills up.
  let waitAt = 0;
  if (lift?.rider) {
    for (const walker of lift.walkers) {
      if (walker.trip === position || walker.resting || walker.gardens.court !== routes.court ||
          !walker.gardens.lift || walker.trip.commute < walker.gardens.lift.to) continue;
      const ahead = walker.trip.loop;
      if (ahead > 0 && (ahead <= length / 2) !== backwards) continue;
      const gap = ahead > 0 ? Math.min(ahead, length - ahead) : walker.trip.commute - walker.gardens.commute.length;
      if (gap < remaining) waitAt = Math.max(waitAt, gap + LIFT_QUEUE_GAP);
    }
  }
  const step = Math.min(distance, Math.max(0, remaining - waitAt));
  position.loop = step >= remaining ? 0 : position.loop + (backwards ? -step : step);
}

function distanceToGate(routes: GardenRoutes, along: number) {
  if (along === 0) return 0;
  const forward = routes.loop.length - along;
  return routes.promenade === undefined ? Math.min(along, forward) : forward;
}

export function remainingRecall(routes: GardenRoutes, position: GardenPosition) {
  return distanceToGate(routes, position.loop) + position.commute;
}

/** Sample the remaining return by distance, keeping corners and the path through the lift. */
export function placeOnRecall(routes: GardenRoutes, position: GardenPosition, distance: number, out: Vector3) {
  const around = distanceToGate(routes, position.loop);
  if (distance < around) {
    const along = routes.promenade === undefined && position.loop <= routes.loop.length / 2 ? position.loop - distance : position.loop + distance;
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
  const priorLength = oldRoutes.commute.length;
  const length = newRoutes.commute.length;
  if (!priorLength || !length) return { commute: 0, loop: 0 };
  const oldLift = oldRoutes.lift;
  const lift = newRoutes.lift;
  const distance = position.commute;
  const oldLoop = oldRoutes.loop.length;
  const newLoop = newRoutes.loop.length;
  const loop = oldLoop === newLoop ? position.loop : position.loop / oldLoop * newLoop;
  if (distance === priorLength) return { commute: length, loop };
  let commute: number;
  if (!oldLift || !lift) commute = distance / priorLength * length;
  else if (distance === oldLift.to) commute = lift.to;
  else if (distance <= oldLift.from) commute = distance / oldLift.from * lift.from;
  else if (distance <= oldLift.to) commute = lift.from + (distance - oldLift.from) / (oldLift.to - oldLift.from) * (lift.to - lift.from);
  else commute = lift.to + (distance - oldLift.to) / (priorLength - oldLift.to) * (length - lift.to);
  return { commute, loop };
}
