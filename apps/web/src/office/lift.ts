export const LIFT_LANDING_TOP = 0.095;
export const LIFT_CAR_DEPTH = 0.98;
export const LIFT_SIDE_CLEARANCE = 0.52;
export const LIFT_GROUND_LANDING_OFFSET = LIFT_CAR_DEPTH / 2 + 0.03;
export const LIFT_GATE_GAP = 0.62;
const EMPTY_SPEED = 8.5;

export interface LiftPath {
  from: number;
  to: number;
  landingAt: number;
  boardAt: number;
  groundAt: number;
  upper: number;
  ground: number;
}

/** The platform surface and the lowest point of a riding figure's feet share this height. */
export function liftRideHeight(path: LiftPath | undefined, distance: number) {
  if (!path || distance < path.boardAt || distance > path.groundAt) return undefined;
  const fraction = (distance - path.boardAt) / (path.groundAt - path.boardAt);
  return path.upper + (path.ground - path.upper) * fraction;
}

export class LiftCabin {
  constructor(public height: number) {}

  advance(path: LiftPath, before: number, distance: number, seconds: number) {
    if (before <= path.boardAt && distance > before) {
      this.dock(path.upper, seconds);
      if (this.height !== path.upper) distance = Math.min(distance, Math.max(before, path.boardAt - LIFT_GATE_GAP));
    } else if (before >= path.groundAt && distance < before) {
      this.dock(path.ground, seconds);
      if (this.height !== path.ground) distance = Math.max(distance, Math.min(before, path.groundAt + LIFT_GATE_GAP));
    }
    const aboard = liftRideHeight(path, distance);
    if (aboard !== undefined) this.height = aboard;
    else if (liftRideHeight(path, before) !== undefined) {
      this.height = distance < path.boardAt ? path.upper : path.ground;
    }
    return distance;
  }

  private dock(target: number, seconds: number) {
    const delta = target - this.height;
    const step = EMPTY_SPEED * seconds;
    this.height = Math.abs(delta) <= step ? target : this.height + Math.sign(delta) * step;
  }
}
