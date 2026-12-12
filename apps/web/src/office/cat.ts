import { DynamicDrawUsage, Euler, Group, Matrix4, Quaternion, Vector3 } from 'three';
import { PAVILION_DECK, pavilionFurniture, pavilionFront } from './campusPlan';
import { DESK_STANDING_Z, catCushion, deskPosition, type FloorPoint } from './floorPlan';
import { floorNavigation, measureRoute, navigation, placeOnRoute, type MeasuredRoute, type FindRoute } from './navigation';
import type { Blocks, Palette } from './scenery';

export const CAT_RADIUS = 0.56; // Includes the tail and enough room for the cat to turn in place.
const CAT_SPEED = 0.69;
const WAKE_SECONDS = 0.55;
const SLEEP_BLEND = 0.48;
/** t-6313 step 5: how long a held cat takes to doze off at a stop that is not its nap. */
const DOZE_SECONDS = 2.4;
type CatStopKind = 'nap' | 'watch';
interface CatWaypoint extends FloorPoint { stop?: CatStopKind }
interface CatStop { kind: CatStopKind; distance: number; begins: number; duration: number }
/** `find`, `origin` and `y` let the cat leave its circuit (t-6313 step 5b): paths on the same floor or forecourt, around the same
 *  furniture. */
export interface CatRoute extends MeasuredRoute { stops: CatStop[]; duration: number; find: FindRoute; origin: Vector3; y: number }

function circuit(points: readonly CatWaypoint[], route: FindRoute, origin: Vector3, y: number): CatRoute | undefined {
  const waypoints = [points[0]!];
  const pauses: { kind: CatStopKind; index: number }[] = [];
  for (let i = 0; i < points.length; i++) {
    const current = points[i]!;
    if (current.stop) pauses.push({ kind: current.stop, index: waypoints.length - 1 });
    const leg = route(current, points[(i + 1) % points.length]!);
    if (!leg) return undefined;
    waypoints.push(...leg.slice(1));
  }
  const path = measureRoute(waypoints.map(({ x, z }) => new Vector3(x + origin.x, y, z + origin.z)));
  let delay = 0;
  const stops = pauses.map(({ kind, index }) => {
    const distance = path.ends[index - 1] ?? 0;
    const duration = kind === 'nap' ? 3.40 : 1.65;
    const begins = distance / CAT_SPEED + delay;
    delay += duration;
    return { kind, distance, begins, duration };
  });
  return { ...path, stops, duration: path.length / CAT_SPEED + delay, find: route, origin, y };
}

export function officeCatRoute(origin: Vector3, desks: number, bench = false) {
  return circuit([
    { ...catCushion, stop: 'nap' }, { x: 3.34, z: -3.32 }, { x: 1.24, z: -3.54, stop: 'watch' },
    { x: 1.23, z: 1.84 }, { x: 0.92, z: 3.58 }, { x: 1.85, z: 2.12 }, { x: 1.35, z: -1.60 },
  ], floorNavigation(desks, CAT_RADIUS, bench), origin, origin.y + 0.095);
}

export function courtyardCatRoute(hub: Vector3) {
  const route = navigation(pavilionFurniture, CAT_RADIUS, (x, z) =>
    Math.abs(x) <= PAVILION_DECK.width / 2 - CAT_RADIUS && z >= 1.94 && z <= pavilionFront - CAT_RADIUS);
  return circuit([
    { x: -0.82, z: 1.98 }, { x: 0.82, z: 1.98 }, { x: 2.68, z: 2.59 },
    { x: 0, z: 2.70, stop: 'watch' }, { x: -2.68, z: 2.59 },
  ], route, hub, 0.152);
}

/** A walk from `from` to `to` around the route's furniture, at its height; undefined when either end is blocked or out of reach. */
export function catPath(route: CatRoute, from: Vector3, to: Vector3): MeasuredRoute | undefined {
  const { origin, y } = route;
  const points = route.find({ x: from.x - origin.x, z: from.z - origin.z }, { x: to.x - origin.x, z: to.z - origin.z });
  return points && measureRoute(points.map(({ x, z }) => new Vector3(x + origin.x, y, z + origin.z)));
}

/** Where the cat waits for an agent who needs you, on the floor (t-6313 step 5b): in the aisle beside the agent's place at
 *  desk `index`, out of its way, turned to it. Undefined when no such spot can be reached from the circuit. */
export function catSeatAtDesk(route: CatRoute, index: number) {
  const { x, z } = deskPosition(index);
  const face = new Vector3(x + route.origin.x, route.y, z + DESK_STANDING_Z + route.origin.z);
  for (const [dx, dz] of DESK_SEATS) {
    const spot = new Vector3(x + dx + route.origin.x, route.y, z + dz + route.origin.z);
    if (catPath(route, route.points[0]!, spot)) return { spot, face };
  }
  return undefined;
}

/** Where the cat waits on the forecourt for an agent in a building who needs you: the point of its circuit nearest that building. */
export function catSeatNear(route: CatRoute, building: Vector3) {
  const spot = placeOnRoute(route, circuitDistanceNear(route, building), new Vector3());
  return { spot, face: building.clone().setY(route.y) };
}

/** The distance along the circuit of its point nearest `to`, at a step of a tenth of a unit. */
export function circuitDistanceNear(route: CatRoute, to: Vector3) {
  const point = new Vector3();
  let best = 0;
  let nearest = Infinity;
  for (let distance = 0; distance < route.length; distance += 0.1) {
    placeOnRoute(route, distance, point);
    const gap = (point.x - to.x) ** 2 + (point.z - to.z) ** 2;
    if (gap < nearest) {
      nearest = gap;
      best = distance;
    }
  }
  return best;
}

/** Beside a desk's standing place (its local offset): clear of the desks in front and behind, and far enough from the agent that
 *  the crowd never pushes them apart. */
const DESK_SEATS = [[0.78, 0.92], [-0.78, 0.92], [0.86, 0.66], [-0.86, 0.66]] as const;

/** t-6313 step 5b: a walk off the circuit, to the agent who needs you (`face`: it waits there, turned to them) or back to the
 *  circuit (`resume`: where it goes on with its round). */
export interface CatTrip { path: MeasuredRoute; at: number; key: string; face?: Vector3; resume?: number }

function ease(progress: number) {
  const t = Math.max(0, Math.min(1, progress));
  return t * t * (3 - 2 * t);
}

/** A local clock keeps the cat's pose and location fixed while motion is paused. */
export class CatPatrol {
  private elapsed: number;
  private motionTime: number;
  private stop?: CatStop;
  distance = 0;
  settling = 0;
  sleeping = 0;
  watching = 0;
  /** t-6313 step 5: the office is quiet, so the cat stays at the stop it reached and dozes off there; how far asleep. */
  private held = false;
  private drowse = 0;

  constructor(private readonly route: CatRoute, elapsed = 0, motionTime = elapsed, private detour?: CatTrip) {
    this.elapsed = elapsed % route.duration;
    this.motionTime = motionTime;
  }

  /** The walk off the circuit it is on, if any, kept across a rebuild of the same place. */
  get trip() { return this.detour; }
  /** The agent it went to (t-6313 step 5b), while it walks there or waits there. */
  get called() { return this.detour?.face ? this.detour.key : undefined; }
  /** Whether it is on its way to, or waiting at, `spot`. */
  calledTo(key: string, spot: Vector3) {
    const trip = this.detour;
    return !!trip?.face && trip.key === key && trip.path.points.at(-1)!.distanceToSquared(spot) < 1e-6;
  }

  /** Goes to the agent who needs you along `path`, and waits at its end turned to `face`. `instant` (reduced motion): already there. */
  call(key: string, path: MeasuredRoute, face: Vector3, instant = false) {
    this.detour = { path, at: instant ? path.length : 0, key, face };
    this.leaveRound(instant);
  }

  /** Walks `path` back to its circuit, and goes on with its round from `resume` along it. */
  release(path: MeasuredRoute, resume: number, instant = false) {
    this.detour = { path, at: instant ? path.length : 0, key: '', resume };
    this.leaveRound(instant);
  }

  private leaveRound(instant: boolean) {
    this.stop = undefined;
    this.held = false;
    this.drowse = 0;
    this.sleeping = 0;
    this.watching = 0;
    this.settling = instant ? 1 : 0;
  }

  /** Which way it faces: its nose along the way it walks, or to the agent it waits for. Undefined on a walk of no length. */
  heading(next: Vector3, back: Vector3) {
    const trip = this.detour;
    if (trip?.face && trip.at >= trip.path.length) {
      placeOnRoute(trip.path, trip.at, back);
      next.copy(trip.face);
    } else if (trip) {
      placeOnRoute(trip.path, Math.min(trip.path.length, trip.at + 0.12), next);
      placeOnRoute(trip.path, Math.max(0, trip.at - 0.12), back);
    } else {
      const { length } = this.route;
      placeOnRoute(this.route, (this.distance + 0.12) % length, next);
      placeOnRoute(this.route, (this.distance + length - 0.12) % length, back);
    }
    const dx = back.x - next.x;
    const dz = back.z - next.z;
    return dx * dx + dz * dz > 1e-8 ? Math.atan2(dx, dz) : undefined;
  }

  get time() { return this.elapsed; }
  get animationTime() { return this.motionTime; }
  get stopped() { return this.stop !== undefined; }
  /** Held at a stop and fully asleep: nothing about the cat moves any more (its breath aside), so the scene may stop drawing. */
  get asleep() { return this.held && this.sleeping >= 1 && this.settling >= 1; }

  /** `quiet` (t-6313 step 5): nothing else in the office moves. The cat walks on to its next stop, stays there and falls asleep; when
   *  the office stirs again it wakes and goes on with its round. */
  advance(seconds: number, out: Vector3, quiet = false) {
    this.motionTime += seconds;
    if (this.detour) {
      this.walkTrip(this.detour, seconds, out);
      return;
    }
    if (quiet && this.stop) {
      this.held = true;
      this.drowse = Math.min(1, this.drowse + seconds / DOZE_SECONDS);
      this.settling = Math.min(1, this.settling + seconds / 0.24);
      this.sleeping = Math.max(this.stop.kind === 'nap' ? Math.min(1, this.sleeping + seconds / SLEEP_BLEND) : 0, ease(this.drowse));
      this.watching = this.stop.kind === 'watch' ? this.settling * (1 - this.sleeping) : 0;
      placeOnRoute(this.route, this.stop.distance, out);
      return;
    }
    if (this.held) {
      this.held = false;
      // Waking from a doze at a stop that was not its nap: the stop's own remaining time is the wake-up.
      if (this.stop && this.stop.kind !== 'nap' && this.drowse > 0) this.wake(out);
    }
    this.drowse = Math.max(0, this.drowse - seconds / WAKE_SECONDS);
    this.elapsed = (this.elapsed + seconds) % this.route.duration;
    this.sample(out);
    this.sleeping = Math.max(this.sleeping, ease(this.drowse));
  }

  private walkTrip(trip: CatTrip, seconds: number, out: Vector3) {
    trip.at = Math.min(trip.path.length, trip.at + seconds * CAT_SPEED);
    placeOnRoute(trip.path, trip.at, out);
    const there = trip.at >= trip.path.length;
    if (there && trip.resume !== undefined) {
      this.detour = undefined;
      this.elapsed = this.timeAt(trip.resume);
      this.sample(out);
      return;
    }
    this.distance = trip.at;
    // Waiting: it settles and looks at the agent, with only a small turn of the head.
    this.settling = there ? Math.min(1, this.settling + seconds / 0.24) : 0;
    this.watching = 0.3 * this.settling;
  }

  /** The circuit's clock at `distance` along it: walking time plus the stops before it. */
  private timeAt(distance: number) {
    let delay = 0;
    for (const stop of this.route.stops) if (stop.distance < distance) delay += stop.duration;
    return (distance / CAT_SPEED + delay) % this.route.duration;
  }

  wake(out: Vector3) {
    if (!this.stop) return;
    const remaining = Math.min(WAKE_SECONDS, this.elapsed - this.stop.begins);
    const wake = this.stop.begins + this.stop.duration - remaining;
    if (this.elapsed < wake) {
      this.elapsed = wake;
      this.sample(out);
    }
  }

  private sample(out: Vector3) {
    let delay = 0;
    this.stop = undefined;
    this.settling = this.sleeping = this.watching = 0;
    for (const stop of this.route.stops) {
      if (this.elapsed < stop.begins) break;
      const into = this.elapsed - stop.begins;
      const remaining = stop.duration - into;
      if (remaining > 0) {
        this.stop = stop;
        this.settling = ease(Math.min(into, remaining) / 0.24);
        if (stop.kind === 'nap') this.sleeping = ease(Math.min(into, remaining) / SLEEP_BLEND);
        else this.watching = this.settling;
        this.distance = stop.distance;
        placeOnRoute(this.route, this.distance, out);
        return;
      }
      delay += stop.duration;
    }
    this.distance = (this.elapsed - delay) * CAT_SPEED;
    placeOnRoute(this.route, this.distance, out);
  }
}

const UP = new Vector3(0, 1, 0);
/** Where the cat's soft shadow lies from it on the ground, in the world (away from the day sun, as the figures'), and its size. */
export const CAT_SHADOW_OFFSET = { x: 0.07, z: -0.06 } as const;
const CAT_SHADOW_SIZE = { x: 1.0, z: 1.3 } as const;

export function officeCat(b: Blocks, p: Palette, route: CatRoute, previous?: CatPatrol) {
  const fur = p.suit[1]!.clone().lerp(p.wood, 0.28);
  const stripes = fur.clone().lerp(p.ink, 0.45);
  const cream = p.porcelain.clone().lerp(fur, 0.29);
  const nose = p.ink.clone().lerp(fur, 0.18);
  const body = [
    [0, 0.205, 0.012, 0.37, 0.23, 0.53, fur],
    [0, 0.329, 0.038, 0.28, 0.023, 0.059, stripes], [0, 0.323, 0.153, 0.26, 0.022, 0.058, stripes],
    [0, 0.267, -0.204, 0.305, 0.034, 0.083, p.accent],
  ] as const;
  const head = [
    [0, 0.325, -0.265, 0.32, 0.23, 0.25, fur],
    [-0.108, 0.47, -0.263, 0.079, 0.13, 0.09, fur], [0.108, 0.47, -0.263, 0.079, 0.13, 0.09, fur],
    [-0.108, 0.467, -0.306, 0.043, 0.072, 0.012, cream], [0.108, 0.467, -0.306, 0.043, 0.072, 0.012, cream],
    [0, 0.279, -0.377, 0.173, 0.072, 0.058, cream], [0, 0.302, -0.409, 0.048, 0.033, 0.025, nose],
    [0, 0.44, -0.262, 0.061, 0.014, 0.117, stripes],
    [-0.091, 0.352, -0.389, 0.045, 0.038, 0.022, nose], [0.091, 0.352, -0.389, 0.045, 0.038, 0.022, nose],
  ] as const;
  const paws = [-1, 1].flatMap((side) => [-1, 1].map((end) =>
    [side * 0.127, 0.071, end * 0.168, 0.108, 0.142, 0.126, end < 0 ? cream : fur] as const));
  const tail = [
    [0, 0.287, 0.323, 0.085, 0.083, 0.178, fur], [0, 0.381, 0.395, 0.082, 0.194, 0.085, fur],
    [0, 0.482, 0.398, 0.078, 0.061, 0.081, stripes],
  ] as const;
  const mesh = b.figure([...body, ...head, ...paws, ...tail], false, 'bevel');
  // t-6425: the cat shows only its contact shadow (below), not one from the sun's shadow map, so its walk does not render that map
  // again (shadowPass.ts). It still receives the room's shadows.
  mesh.castShadow = false;
  mesh.instanceMatrix.setUsage(DynamicDrawUsage);
  mesh.computeBoundingSphere();
  if (mesh.boundingSphere) mesh.boundingSphere.radius += 0.12;
  const model = new Group();
  const matrix = new Matrix4();
  const rotation = new Quaternion();
  const angles = new Euler(0, 0, 0, 'YXZ');
  const center = new Vector3();
  const scale = new Vector3();
  const shadow = b.contactShadowBatch(1, p.shadow);
  // The soft shadow lies a little away from the sun whichever way the cat faces, as the figures' do (contactShadows.ts), so that with
  // no shadow-map shadow (t-6425) it still shows beside the body. It turns with the cat, which keeps it long along the body.
  const shadowAt = new Vector3();
  const placeShadow = (heading: number) => {
    shadowAt.set(CAT_SHADOW_OFFSET.x, 0, CAT_SHADOW_OFFSET.z).applyAxisAngle(UP, -heading);
    shadow.setMatrixAt(0, matrix.makeScale(CAT_SHADOW_SIZE.x, 1, CAT_SHADOW_SIZE.z).setPosition(shadowAt.x, 0.002, shadowAt.z + 0.02));
    shadow.instanceMatrix.needsUpdate = true;
  };
  placeShadow(0);
  model.add(shadow, mesh);
  const next = new Vector3();
  const back = new Vector3();
  let lastTime = -1;
  let lastAnimationTime = -1;
  const cadencePerUnit = Math.round(route.length / 0.41) * Math.PI * 2 / route.length;
  const startingTime = previous?.time ?? (route.stops[0]?.kind === 'nap' ? SLEEP_BLEND + 0.22 : 0);
  const patrol = new CatPatrol(route, startingTime, previous?.animationTime, previous?.trip);
  return {
    model,
    patrol,
    route,
    draw(position: Vector3) {
      model.position.copy(position);
      const { time, animationTime, distance, settling, sleeping, watching } = patrol;
      if (lastTime === time && lastAnimationTime === animationTime) return;
      lastTime = time;
      lastAnimationTime = animationTime;
      const heading = patrol.heading(next, back);
      if (heading !== undefined && heading !== model.rotation.y) {
        model.rotation.y = heading;
        placeShadow(heading);
      }
      const cadence = distance * cadencePerUnit;
      const bodyHeight = 1 - 0.34 * sleeping;
      const breath = Math.sin(animationTime * 4.6) * 0.009 * sleeping;
      let instance = 0;
      for (const [x, y, z, w, h, d] of body) {
        mesh.setMatrixAt(instance++, matrix.makeScale(w, h * bodyHeight + breath, d).setPosition(x, y * bodyHeight, z));
      }
      const blink = Math.max(sleeping, Math.max(0, 1 - Math.abs(animationTime % 2.87 - 0.62) * 16));
      rotation.setFromEuler(angles.set(sleeping * 0.22, Math.sin(animationTime * 3.6) * 0.44 * watching + sleeping * 0.55, 0));
      for (let i = 0; i < head.length; i++) {
        const [x, y, z, w, h, d] = head[i]!;
        center.set(x, y - 0.325, z + 0.265).applyQuaternion(rotation);
        center.y += 0.325 - sleeping * 0.13 + breath;
        center.z += -0.265 + sleeping * 0.087;
        scale.set(w, i >= head.length - 2 ? h * (1 - 0.87 * blink) : h, d);
        mesh.setMatrixAt(instance++, matrix.compose(center, rotation, scale));
      }
      for (let i = 0; i < paws.length; i++) {
        const [x, y, z, w, h, d] = paws[i]!;
        const swing = Math.sin(cadence) * (i === 0 || i === 3 ? 1 : -1) * (1 - settling);
        mesh.setMatrixAt(instance++, matrix.makeScale(w, h * bodyHeight, d)
          .setPosition(x * (1 - 0.15 * sleeping), y * bodyHeight + Math.max(0, swing) * 0.04, z + swing * 0.064));
      }
      for (let i = 0; i < tail.length; i++) {
        const [x, y, z, w, h, d] = tail[i]!;
        const sway = Math.sin(animationTime * 5.4) * (i + 1) * 0.009;
        mesh.setMatrixAt(instance++, matrix.makeScale(w, h * (1 - sleeping * 0.48), d)
          .setPosition(x + sway + sleeping * i * 0.076, y * (1 - sleeping * 0.57), z - sleeping * i * 0.046));
      }
      mesh.instanceMatrix.needsUpdate = true;
    },
  };
}
