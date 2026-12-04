import { Vector3 } from 'three';
import type { WalkObstacle } from './floorPlan';
import { clearSegment } from './navigation';

const MAX_OFFSET = 0.78;
const VERTICAL_CLEARANCE = 0.92;
const PASSING_MARGIN = 0.08;

/** A floor or deck on which a figure can step sideways. The walk between them follows its guide. */
export class CrowdSurface {
  private from = { x: 0, z: 0 };
  private to = { x: 0, z: 0 };

  constructor(
    private origin: Vector3,
    private halfWidth: number,
    private halfDepth: number,
    private obstacles: readonly WalkObstacle[],
    private edgeMargin?: number,
  ) {}

  allows(from: Vector3, x: number, z: number, clearance: number) {
    this.from.x = from.x - this.origin.x;
    this.from.z = from.z - this.origin.z;
    this.to.x = x - this.origin.x;
    this.to.z = z - this.origin.z;
    const inset = this.edgeMargin ?? clearance;
    return Math.abs(this.to.x) <= this.halfWidth - inset
      && Math.abs(this.to.z) <= this.halfDepth - inset
      && clearSegment(this.from, this.to, this.obstacles, clearance);
  }
}

export class CrowdBody {
  readonly anchor = new Vector3();
  readonly position = new Vector3();
  headingX = 0;
  headingZ = 0;
  private previous = new Vector3();
  private offsetX = 0;
  private offsetZ = 0;
  private ready = false;
  surface?: CrowdSurface;

  constructor(readonly radius: number, private clearance: number, readonly yieldWeight = 1) {}

  prepare(seconds: number) {
    const dx = this.anchor.x - this.previous.x;
    const dz = this.anchor.z - this.previous.z;
    const lengthSq = dx * dx + dz * dz;
    const changed = !this.ready || lengthSq > 0 || this.anchor.y !== this.previous.y;
    if (this.ready && lengthSq > 0.00000001 && seconds > 0) {
      const length = Math.sqrt(lengthSq);
      this.headingX = dx / length;
      this.headingZ = dz / length;
    } else {
      this.headingX = this.headingZ = 0;
    }
    this.ready = true;
    this.previous.copy(this.anchor);
    this.position.copy(this.anchor);
    if (!this.surface) {
      this.offsetX = this.offsetZ = 0;
      return changed;
    }
    if (Math.abs(this.offsetX) + Math.abs(this.offsetZ) < 0.0005) return changed;
    const restore = Math.max(0, 1 - 4.3 * seconds);
    this.shift(this.offsetX * restore, this.offsetZ * restore);
    return changed;
  }

  shift(dx: number, dz: number) {
    if (!this.surface) return false;
    const x = this.position.x + dx;
    const z = this.position.z + dz;
    const ax = x - this.anchor.x;
    const az = z - this.anchor.z;
    if (ax * ax + az * az > MAX_OFFSET * MAX_OFFSET
      || !this.surface.allows(this.anchor, x, z, this.clearance)
      || !this.surface.allows(this.position, x, z, this.clearance)) return false;
    this.position.x = x;
    this.position.z = z;
    return true;
  }

  remember() {
    this.offsetX = this.position.x - this.anchor.x;
    this.offsetZ = this.position.z - this.anchor.z;
  }
}

function shiftBy(body: CrowdBody, x: number, z: number, distance: number) {
  if (distance <= 0 || !body.surface) return 0;
  if (body.shift(x * distance, z * distance)) return distance;
  const half = distance / 2;
  return body.shift(x * half, z * half) ? half : 0;
}

function leaveRoom(a: CrowdBody, b: CrowdBody, nx: number, nz: number, room: number) {
  const weightA = a.surface ? a.yieldWeight : 0;
  const weightB = b.surface ? b.yieldWeight : 0;
  if (!weightA && !weightB) return 0;
  const share = room * weightA / (weightA + weightB);
  const aMoved = shiftBy(a, nx, nz, share);
  const bMoved = shiftBy(b, -nx, -nz, room - aMoved);
  return aMoved + bMoved + shiftBy(a, nx, nz, room - aMoved - bMoved);
}

function separate(a: CrowdBody, b: CrowdBody) {
  if ((!a.surface && !b.surface) || Math.abs(a.position.y - b.position.y) >= VERTICAL_CLEARANCE) return;
  const dx = a.position.x - b.position.x;
  const dz = a.position.z - b.position.z;
  const gap = a.radius + b.radius + PASSING_MARGIN;
  const distanceSq = dx * dx + dz * dz;
  if (distanceSq >= gap * gap) return;
  // Pass on the right when walking head-on. A stationary figure leaves its waypoint anchored.
  if (a.headingX * b.headingX + a.headingZ * b.headingZ < -0.5) {
    const rightX = -a.headingZ;
    const rightZ = a.headingX;
    const ahead = dx * a.headingX + dz * a.headingZ;
    const width = Math.sqrt(Math.max(0, gap * gap - ahead * ahead));
    const across = dx * rightX + dz * rightZ;
    const side = across < -0.11 ? -1 : 1;
    if (!leaveRoom(a, b, side * rightX, side * rightZ, width - across * side)) {
      leaveRoom(a, b, -side * rightX, -side * rightZ, width + across * side);
    }
    return;
  }
  if (distanceSq > 0.00000001) {
    const distance = Math.sqrt(distanceSq);
    if (!leaveRoom(a, b, dx / distance, dz / distance, gap - distance)) {
      const room = Math.sqrt(gap * gap - distanceSq);
      if (!leaveRoom(a, b, -dz / distance, dx / distance, room)) leaveRoom(a, b, dz / distance, -dx / distance, room);
    }
  } else if (!leaveRoom(a, b, 0, 1, gap)) {
    leaveRoom(a, b, 1, 0, gap);
  }
}

/** Resolve small passing steps within one building's walkable surfaces. No allocation or route search per frame. */
export function arrangeCrowd(bodies: readonly CrowdBody[], seconds: number) {
  let changed = false;
  let canMove = false;
  for (const body of bodies) {
    changed = body.prepare(seconds) || changed;
    canMove ||= !!body.surface;
  }
  if (!canMove || (!changed && seconds === 0)) return;
  // A second pass gives someone nudged toward a third walker a chance to move again.
  for (let pass = 0; pass < 2; pass++) {
    for (let i = 0; i < bodies.length; i++) {
      for (let j = i + 1; j < bodies.length; j++) separate(bodies[i]!, bodies[j]!);
    }
  }
  for (const body of bodies) body.remember();
}
