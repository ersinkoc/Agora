import { FLOOR_D, FLOOR_W, type WalkObstacle } from './floorPlan';

export type WalkInput = 'forward' | 'back' | 'left' | 'right' | 'turn-left' | 'turn-right';
export interface WalkPose { x: number; z: number; yaw: number; pitch: number }

const RADIUS = 0.19;
const SPEED = 2.75;
const TURN_SPEED = 1.65;
const LOOK_LIMIT = Math.PI / 2 - 0.05;

export const entrance = (): WalkPose => ({ x: 0.92, z: 4.18, yaw: 0, pitch: -0.10 });

export function canStand(x: number, z: number, obstacles: readonly WalkObstacle[]): boolean {
  if (Math.abs(x) > FLOOR_W / 2 - RADIUS || Math.abs(z) > FLOOR_D / 2 - RADIUS) return false;
  return !obstacles.some((item) => Math.abs(x - item.x) < item.width / 2 + RADIUS
    && Math.abs(z - item.z) < item.depth / 2 + RADIUS);
}

export function walkStep(pose: WalkPose, keys: ReadonlySet<WalkInput>, seconds: number, obstacles: readonly WalkObstacle[]) {
  // A slow frame cannot take a long leap across a thin obstacle.
  const dt = Math.max(0, Math.min(0.055, seconds));
  const yaw = pose.yaw + (Number(keys.has('turn-right')) - Number(keys.has('turn-left'))) * TURN_SPEED * dt;
  const forward = Number(keys.has('forward')) - Number(keys.has('back'));
  const sideways = Number(keys.has('right')) - Number(keys.has('left'));
  const step = SPEED * dt / Math.max(1, Math.hypot(forward, sideways));
  const nextX = pose.x + (Math.sin(yaw) * forward + Math.cos(yaw) * sideways) * step;
  const nextZ = pose.z + (-Math.cos(yaw) * forward + Math.sin(yaw) * sideways) * step;
  // Resolve axes separately so a visitor can slide along the edge of a table or wall.
  const x = canStand(nextX, pose.z, obstacles) ? nextX : pose.x;
  const z = canStand(x, nextZ, obstacles) ? nextZ : pose.z;
  if (x === pose.x && z === pose.z && yaw === pose.yaw) return pose;
  return { x, z, yaw, pitch: pose.pitch };
}

export function lookAround(pose: WalkPose, dx: number, dy: number): WalkPose {
  const scale = 0.004;
  return { ...pose, yaw: pose.yaw + dx * scale, pitch: Math.max(-LOOK_LIMIT, Math.min(LOOK_LIMIT, pose.pitch - dy * scale)) };
}

const keys = new Map<string, WalkInput>([
  ['KeyW', 'forward'], ['KeyS', 'back'], ['KeyA', 'left'], ['KeyD', 'right'],
  ['ArrowUp', 'forward'], ['ArrowDown', 'back'], ['ArrowLeft', 'turn-left'], ['ArrowRight', 'turn-right'],
]);

/** Input for the focused floor canvas and its touch pad. No pointer lock or global keyboard shortcuts. */
export class WalkControls {
  active = false;
  pose = entrance();
  obstacles: readonly WalkObstacle[] = [];
  private keyboard = new Set<string>();
  private pad = new Set<WalkInput>();
  private movement = new Set<WalkInput>();
  private lastStep?: number;
  private drag?: { id: number; x: number; y: number; dx: number; dy: number; moved: boolean };

  constructor(private canvas: HTMLCanvasElement, private change: () => void, private inspect: () => void, private exit: () => void) {
    canvas.addEventListener('keydown', this.keyDown);
    canvas.addEventListener('keyup', this.keyUp);
    canvas.addEventListener('blur', this.stop);
    canvas.addEventListener('pointerdown', this.down);
    canvas.addEventListener('pointermove', this.move);
    canvas.addEventListener('pointerup', this.up);
    canvas.addEventListener('pointercancel', this.cancelDrag);
    canvas.addEventListener('lostpointercapture', this.cancelDrag);
  }

  get moving() { return this.active && (this.keyboard.size > 0 || this.pad.size > 0); }

  start() {
    this.active = true;
    this.reset();
    this.canvas.focus({ preventScroll: true });
  }

  reset() {
    this.stop();
    this.pose = entrance();
    this.change();
  }

  end() {
    this.active = false;
    this.stop();
  }

  stop = () => {
    this.keyboard.clear();
    this.pad.clear();
    this.lastStep = undefined;
    this.cancelDrag();
  };

  setObstacles(obstacles: readonly WalkObstacle[]) {
    this.obstacles = obstacles;
    if (this.active && !canStand(this.pose.x, this.pose.z, obstacles)) this.reset();
  }

  press(input: WalkInput, pressed: boolean) {
    if (!this.active) return;
    if (pressed) {
      this.pad.add(input);
      this.nudge(input);
    } else {
      this.pad.delete(input);
    }
    this.change();
  }

  nudge(input: WalkInput) {
    if (!this.active) return;
    this.movement.clear();
    this.movement.add(input);
    this.pose = walkStep(this.pose, this.movement, 0.055, this.obstacles);
    this.change();
  }

  advance(now: number) {
    if (!this.moving) { this.lastStep = undefined; return false; }
    this.movement.clear();
    for (const key of this.keyboard) this.movement.add(keys.get(key)!);
    for (const input of this.pad) this.movement.add(input);
    const dt = this.lastStep === undefined ? 1 / 60 : (now - this.lastStep) / 1000;
    this.lastStep = now;
    const prior = this.pose;
    this.pose = walkStep(prior, this.movement, dt, this.obstacles);
    return prior !== this.pose;
  }

  private keyDown = (event: KeyboardEvent) => {
    if (!this.active || event.altKey || event.metaKey || event.ctrlKey) return;
    if (!keys.has(event.code) && !['KeyE', 'Enter', 'Escape'].includes(event.code)) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.code === 'Escape') { if (!event.repeat) this.exit(); return; }
    if (event.code === 'Enter' || event.code === 'KeyE') { if (!event.repeat) this.inspect(); return; }
    this.keyboard.add(event.code);
    this.change();
  };

  private keyUp = (event: KeyboardEvent) => {
    if (!this.keyboard.delete(event.code)) return;
    event.preventDefault();
    event.stopPropagation();
    this.change();
  };

  private down = (event: PointerEvent) => {
    if (!this.active || this.drag || event.button !== 0) return;
    this.canvas.focus({ preventScroll: true });
    this.canvas.setPointerCapture(event.pointerId);
    this.drag = { id: event.pointerId, x: event.clientX, y: event.clientY, dx: 0, dy: 0, moved: false };
  };

  private move = (event: PointerEvent) => {
    if (!this.active || event.pointerId !== this.drag?.id) return;
    const drag = this.drag;
    drag.dx += event.clientX - drag.x;
    drag.dy += event.clientY - drag.y;
    drag.x = event.clientX;
    drag.y = event.clientY;
    if (!drag.moved && Math.hypot(drag.dx, drag.dy) < 4) return;
    this.pose = lookAround(this.pose, drag.dx, drag.dy);
    drag.dx = drag.dy = 0;
    drag.moved = true;
    this.change();
  };

  private up = (event: PointerEvent) => {
    if (event.pointerId !== this.drag?.id) return;
    const tap = !this.drag.moved;
    this.cancelDrag();
    if (tap) this.inspect();
  };

  private cancelDrag = () => { this.drag = undefined; };

  dispose() {
    this.end();
    this.canvas.removeEventListener('keydown', this.keyDown);
    this.canvas.removeEventListener('keyup', this.keyUp);
    this.canvas.removeEventListener('blur', this.stop);
    this.canvas.removeEventListener('pointerdown', this.down);
    this.canvas.removeEventListener('pointermove', this.move);
    this.canvas.removeEventListener('pointerup', this.up);
    this.canvas.removeEventListener('pointercancel', this.cancelDrag);
    this.canvas.removeEventListener('lostpointercapture', this.cancelDrag);
  }
}
