import {
  BoxGeometry, Color, CylinderGeometry, Group, InstancedMesh, Matrix4, MeshBasicMaterial, MeshStandardMaterial, Quaternion, Vector3,
} from 'three';
import type { UiState } from '../model';
import { taskColumns, type OfficeAgent, type OfficeFloor } from './model';

export type Palette = ReturnType<typeof officePalette>;

export function officePalette(element: HTMLElement) {
  const style = getComputedStyle(element);
  const color = (token: string) => new Color(style.getPropertyValue(`--${token}`).trim());
  const back = color('surface-0');
  const panel = color('surface-1');
  const slab = color('surface-2');
  const line = color('border');
  const ink = color('text');
  const muted = color('text-muted');
  const accent = color('accent');
  const mint = color('agent-mint');
  return {
    back: back.clone().lerp(accent, 0.018), panel, slab, line, ink, muted, accent, mint,
    lane: slab.clone().lerp(accent, 0.15),
    tile: [slab.clone().lerp(accent, 0.032), slab.clone().lerp(ink, 0.026)],
    suit: ['sky', 'rose', 'violet', 'teal', 'slate'].map((hue) => color(`agent-${hue}`)),
    states: {
      working: color('state-working'), 'needs-you': color('state-needs-you'),
      idle: color('state-idle'), finished: color('state-finished'), unknown: color('state-unknown'),
    } satisfies Record<UiState, Color>,
  };
}

/** Per-scene geometry and two materials. Architecture is one instanced draw per material. */
export class Blocks {
  private geometry = new BoxGeometry();
  private cylinder = new CylinderGeometry(0.5, 0.5, 1, 8).rotateX(Math.PI / 2);
  private conduit = new CylinderGeometry(0.48, 0.48, 1, 8, 1, true);
  private glass = new MeshBasicMaterial({ transparent: true, opacity: 0.17, depthWrite: false });
  private solid = new MeshStandardMaterial({ roughness: 0.85 });
  private light = new MeshBasicMaterial();
  private matrix = new Matrix4();
  private opaque: { transform: Matrix4; color: Color }[] = [];
  private glow: typeof this.opaque = [];
  private pipes: typeof this.opaque = [];
  private batches: InstancedMesh[] = [];

  add(x: number, y: number, z: number, w: number, h: number, d: number, color: Color, glow = false) {
    const transform = new Matrix4().makeScale(w, h, d).setPosition(x, y, z);
    (glow ? this.glow : this.opaque).push({ transform, color });
  }

  addPipe(from: Vector3, to: Vector3, color: Color) {
    const axis = to.clone().sub(from);
    const length = axis.length();
    const center = from.clone().lerp(to, 0.5);
    const orientation = new Quaternion().setFromUnitVectors(new Vector3(0, 1, 0), axis.normalize());
    this.pipes.push({ transform: new Matrix4().compose(center, orientation, new Vector3(1, length, 1)), color });
  }

  flush(group: Group) {
    for (const [parts, material, geometry] of [
      [this.opaque, this.solid, this.geometry], [this.glow, this.light, this.geometry], [this.pipes, this.glass, this.conduit],
    ] as const) {
      if (!parts.length) continue;
      const batch = new InstancedMesh(geometry, material, parts.length);
      parts.forEach(({ transform, color }, i) => { batch.setMatrixAt(i, transform); batch.setColorAt(i, color); });
      this.batches.push(batch);
      group.add(batch);
      parts.length = 0;
    }
  }

  // Moving models get their own small instance batch and share the scene's geometry and materials.
  figure(parts: readonly (readonly [number, number, number, number, number, number, Color])[], glow = false, rounded = false) {
    const instance = new InstancedMesh(rounded ? this.cylinder : this.geometry, glow ? this.light : this.solid, parts.length);
    parts.forEach(([x, y, z, w, h, d, color], i) => {
      instance.setMatrixAt(i, this.matrix.makeScale(w, h, d).setPosition(x, y, z));
      instance.setColorAt(i, color);
    });
    this.batches.push(instance);
    return instance;
  }

  dispose() {
    this.batches.forEach((batch) => batch.dispose());
    this.batches.length = 0;
    this.geometry.dispose();
    this.cylinder.dispose();
    this.conduit.dispose();
    this.glass.dispose();
    this.solid.dispose();
    this.light.dispose();
  }
}

export const FLOOR_W = 12.4;
export const FLOOR_D = 10.1;
export const LEVEL_H = 3.65;

function plants(b: Blocks, p: Palette, x: number, y: number, z: number, scale = 1) {
  b.add(x, y + 0.18 * scale, z, 0.68 * scale, 0.36 * scale, 0.68 * scale, p.line);
  b.add(x, y + 0.55 * scale, z, 0.13 * scale, 0.77 * scale, 0.13 * scale, p.muted);
  for (let i = 0; i < 3; i++) {
    b.add(x + (i - 1) * 0.18 * scale, y + (1.07 + (i % 2) * 0.3) * scale, z, 0.55 * scale, 0.52 * scale, 0.49 * scale, p.mint.clone().lerp(p.panel, 0.22 + i * 0.13));
  }
}

function lamp(b: Blocks, p: Palette, x: number, z: number) {
  b.add(x, 0.85, z, 0.1, 1.7, 0.1, p.muted);
  b.add(x, 1.7, z, 0.38, 0.17, 0.38, p.ink, true);
}

export function plaza(b: Blocks, p: Palette, hubs: readonly Vector3[], size: number, center: Vector3) {
  b.add(center.x, -0.5, center.z, size, 0.65, size, p.panel);
  const step = size / 24;
  for (let i = -11; i <= 11; i++) {
    b.add(center.x + i * step, -0.165, center.z, 0.022, 0.015, size, p.line);
    b.add(center.x, -0.16, center.z + i * step, size, 0.015, 0.022, p.line);
  }
  for (const hub of hubs) {
    const z = hub.z;
    b.add(hub.x, -0.07, z, 15.1, 0.2, 13.8, p.lane);
    for (const x of [-7, 7]) {
      plants(b, p, hub.x + x, 0.04, z + 4.9, 1.2);
      lamp(b, p, hub.x + x, z + 1.8);
    }
    for (let i = -3; i <= 3; i++) b.add(hub.x + i * 0.66, 0.05, z + 6.35, 0.12, 0.025, 0.54, p.muted);
  }
}

export function courtyard(b: Blocks, p: Palette, at: Vector3) {
  const { x, z } = at;
  b.add(x, 0.04, z, 7.6, 0.24, 5.2, p.lane);
  b.add(x, 0.19, z, 3.8, 0.16, 2.8, p.accent);
  b.add(x, 0.28, z, 3.56, 0.13, 2.56, p.back);
  b.add(x, 0.74, z, 0.8, 0.8, 0.8, p.slab);
  b.add(x, 1.24, z, 0.58, 0.23, 0.58, p.accent, true);
  for (const side of [-1, 1]) {
    const end = x + side * 3;
    plants(b, p, end, 0.2, z - 1.7);
    b.add(end, 0.43, z + 0.1, 0.95, 0.19, 1.8, p.muted);
    b.add(end + side * 0.38, 0.73, z + 0.1, 0.19, 0.5, 1.8, p.line);
  }
}

export function officeFloor(b: Blocks, p: Palette, origin: Vector3, floor: OfficeFloor | undefined, online: boolean, selected: boolean) {
  const { x, y, z } = origin;
  const main = online ? p.accent : p.states.idle;
  const block = (dx: number, dy: number, dz: number, w: number, h: number, d: number, color: Color, glow = false) =>
    b.add(x + dx, y + dy, z + dz, w, h, d, color, glow);
  block(0, -0.22, 0, FLOOR_W, 0.44, FLOOR_D, p.line);
  block(0, -0.014, 0, FLOOR_W - 0.16, 0.08, FLOOR_D - 0.16, p.slab);
  block(0, -0.23, FLOOR_D / 2 + 0.01, FLOOR_W - 0.18, 0.09, 0.045, selected ? p.ink : main, online);
  for (const corner of [-5.91, 5.91]) block(corner, -0.24, 5.04, 0.3, 0.46, 0.16, p.muted);
  // Cutaway: the back and the sides keep the building silhouette while the desks remain in view.
  block(0, 0.81, -4.95, 12.25, 1.62, 0.13, p.line);
  block(0, 1.67, -4.95, 12.25, 0.11, 0.16, p.muted);
  for (const side of [-1, 1]) {
    block(side * 6.07, 0.47, 0, 0.14, 0.12, 9.84, p.muted);
    for (const post of [-4.85, -2.35, 0.15, 2.65, 4.85]) block(side * 6.07, 0.22, post, 0.14, 0.49, 0.14, p.line);
    block(side * 5.92, 0.7, -4.75, 0.33, 1.42, 0.35, main);
  }
  for (let i = -5; i <= 5; i++) {
    block(i + 0.5, 1.16, -4.869, 0.81, 0.46, 0.04, p.lane);
    block(i + 0.5, 0.96, -4.84, 0.72, 0.035, 0.04, main, online);
  }
  for (let i = -4; i <= 4; i++) {
    for (let j = -4; j <= 4; j++) block(i * 1.29, 0.035, j * 1.04, 1.26, 0.025, 1.01, p.tile[(i + j + 10) % 2]!);
  }
  const taskColors = [p.muted, p.states.working, p.accent, p.states.finished];
  block(3.42, 0.87, -4.61, 4.37, 1.65, 0.15, p.muted);
  block(3.42, 0.96, -4.52, 4.24, 1.44, 0.055, p.panel);
  taskColumns.forEach((status, i) => {
    const column = 1.86 + i * 1.03;
    const color = taskColors[i]!;
    block(column, 1.52, -4.48, 0.88, 0.085, 0.032, color, true);
    const count = floor?.tasks.filter((task) => task.status === status).length ?? 0;
    for (let j = 0; j < Math.min(4, count); j++) {
      block(column, 1.3 - j * 0.26, -4.475, 0.73, 0.17, 0.041, color);
      block(column - 0.08, 1.32 - j * 0.26, -4.45, 0.44, 0.026, 0.013, p.panel);
    }
  });

  // A meeting table, a low bookcase, a plant and a sofa form the common area by the board.
  block(3.95, 0.66, 0.4, 2.76, 0.13, 1.48, p.muted);
  block(3.95, 0.35, 0.4, 0.24, 0.69, 0.24, p.line);
  block(3.95, 0.75, 0.4, 0.48, 0.035, 0.28, p.accent);
  for (const side of [-1, 1]) {
    for (const chair of [3.3, 4.6]) {
      block(chair, 0.43, 0.4 + side * 1.22, 0.59, 0.13, 0.6, p.lane);
      block(chair, 0.68, 0.4 + side * 1.47, 0.59, 0.53, 0.11, p.lane);
      block(chair, 0.22, 0.4 + side * 1.22, 0.16, 0.43, 0.16, p.line);
    }
  }
  block(4.4, 0.25, 3.94, 2.58, 0.48, 0.97, p.lane);
  block(4.4, 0.61, 4.32, 2.58, 0.57, 0.23, p.lane);
  for (const dx of [3.26, 5.54]) block(dx, 0.49, 3.94, 0.27, 0.58, 0.97, p.lane);
  block(-4.52, 0.57, -4.58, 2.07, 1.12, 0.45, p.line);
  for (let i = 0; i < 7; i++) block(-5.4 + i * 0.25, 0.92, -4.31, 0.13, 0.42 - (i % 3) * 0.06, 0.28, p.suit[i % p.suit.length]!);
  plants(b, p, x + 5.58, y + 0.05, z + 2.85, 0.8);
  plants(b, p, x - 5.44, y + 0.05, z + 4.31, 0.63);
}

export function desk(b: Blocks, p: Palette, at: Vector3, agent: OfficeAgent, online: boolean) {
  const { x, y, z } = at;
  const status = online ? p.states[agent.state] : p.states.idle;
  b.add(x, y + 0.69, z - 0.7, 1.72, 0.15, 0.87, p.muted);
  for (const leg of [-0.71, 0.71]) b.add(x + leg, y + 0.34, z - 0.7, 0.11, 0.68, 0.73, p.line);
  b.add(x - 0.14, y + 1.1, z - 0.97, 0.77, 0.49, 0.095, p.line);
  b.add(x - 0.14, y + 1.11, z - 0.915, 0.69, 0.41, 0.03, p.back);
  for (let i = 0; i < 3; i++) b.add(x - 0.23 + i * 0.07, y + 1.23 - i * 0.09, z - 0.894, 0.32 - i * 0.07, 0.025, 0.025, status, online);
  b.add(x - 0.12, y + 0.78, z - 0.47, 0.57, 0.056, 0.22, p.line);
  b.add(x + 0.61, y + 0.85, z - 0.62, 0.16, 0.18, 0.16, p.lane);
  b.add(x, y + 0.42, z + 0.17, 0.59, 0.12, 0.6, p.lane);
  b.add(x, y + 0.72, z + 0.41, 0.62, 0.56, 0.12, p.lane);
  b.add(x, y + 0.21, z + 0.16, 0.18, 0.41, 0.18, p.line);
  b.add(x, y + 0.055, z + 0.03, 1.64, 0.021, 0.93, status.clone().lerp(p.slab, 0.82));
}

export function avatar(b: Blocks, p: Palette, agent: OfficeAgent, index: number, online: boolean) {
  const human = new Group();
  const status = online ? p.states[agent.state] : p.states.idle;
  const suit = online ? p.suit[index % p.suit.length]! : p.muted;
  human.add(b.figure([
    [0, 0.67, 0, 0.5, 0.47, 0.31, suit],
    [0, 1.02, -0.035, 0.41, 0.39, 0.37, p.ink.clone().lerp(p.muted, 0.45)],
    [0, 1.24, -0.015, 0.46, 0.15, 0.42, suit],
    [-0.31, 0.63, -0.06, 0.14, 0.36, 0.14, suit],
    [0.31, 0.63, -0.06, 0.14, 0.36, 0.14, suit],
    [-0.13, 0.3, 0.03, 0.18, 0.36, 0.19, p.line],
    [0.13, 0.3, 0.03, 0.18, 0.36, 0.19, p.line],
    [-0.13, 0.14, -0.047, 0.21, 0.11, 0.26, p.muted],
    [0.13, 0.14, -0.047, 0.21, 0.11, 0.26, p.muted],
    [0, 1.02, -0.226, 0.32, 0.12, 0.027, p.back],
  ]));
  const icon = agent.state === 'needs-you' && online
    ? [[0, 1.76, 0, 0.085, 0.23, 0.085, status], [0, 1.56, 0, 0.084, 0.075, 0.084, status]] as const
    : [[0, 1.53, 0, 0.21, 0.11, 0.21, status]] as const;
  const marker = b.figure(icon, online);
  human.add(marker);
  return { human, marker };
}

export function pet(b: Blocks, p: Palette, type: 'cat' | 'iguana') {
  const color = type === 'cat' ? p.suit[1]! : p.mint;
  const silhouette = type === 'cat' ? [
    [0, 0.21, 0, 0.41, 0.26, 0.61, color], [0, 0.33, -0.32, 0.33, 0.29, 0.26, color],
    [-0.116, 0.51, -0.33, 0.072, 0.16, 0.09, color], [0.116, 0.51, -0.33, 0.072, 0.16, 0.09, color],
    [0, 0.33, 0.35, 0.095, 0.096, 0.32, color], [0, 0.48, 0.48, 0.095, 0.29, 0.095, color],
  ] as const : [
    [0, 0.13, 0, 0.32, 0.16, 0.68, color], [0, 0.16, -0.37, 0.25, 0.16, 0.25, color],
    [0, 0.12, 0.46, 0.14, 0.09, 0.45, color], [0.032, 0.09, 0.77, 0.075, 0.065, 0.25, color],
    [0, 0.25, -0.02, 0.066, 0.12, 0.35, p.muted], [-0.22, 0.075, 0.05, 0.21, 0.09, 0.37, color],
    [0.22, 0.075, 0.05, 0.21, 0.09, 0.37, color],
  ] as const;
  const feet = [-1, 1].flatMap((side) => [-1, 1].map((end) => [side * 0.137, 0.09, end * 0.21, 0.11, 0.175, 0.13, color] as const));
  return b.figure(type === 'cat' ? [...silhouette, ...feet] : silhouette);
}

export function paper(b: Blocks, p: Palette, kind: 'message' | 'task'): Group {
  const plane = new Group();
  if (kind === 'message') {
    // Two folded wings and a raised spine. The two sides shade differently as the plane banks.
    for (const sign of [-1, 1]) {
      const wing = b.figure([[sign * 0.15, 0, 0, 0.32, 0.036, 0.59, sign < 0 ? p.ink : p.accent]], true);
      wing.rotation.y = sign * -0.32;
      wing.rotation.z = sign * 0.45;
      plane.add(wing);
    }
    plane.add(b.figure([[0, -0.035, 0.02, 0.087, 0.07, 0.7, p.ink]], true));
  } else {
    plane.add(b.figure([[0, 0, 0, 0.53, 0.13, 0.71, p.accent], [0, 0.078, 0, 0.43, 0.042, 0.59, p.panel], [0, 0.104, 0, 0.28, 0.028, 0.046, p.ink]], true));
  }
  return plane;
}

export function tube(b: Blocks, p: Palette, from: Vector3, to: Vector3) {
  const x = (from.x + to.x) / 2;
  const y = (from.y + to.y) / 2;
  const z = (from.z + to.z) / 2;
  const dx = Math.abs(to.x - from.x);
  const dy = Math.abs(to.y - from.y);
  const dz = Math.abs(to.z - from.z);
  const length = dx + dy + dz;
  if (length < 0.03) return;
  const rail = p.accent.clone().lerp(p.slab, 0.55);
  b.addPipe(from, to, p.accent);
  // Braces support the transparent conduit and leave the capsule visible along the run.
  for (const side of [-1, 1]) {
    const ox = dx ? 0 : side * 0.34;
    const oy = dy ? 0 : -0.32;
    const oz = dx ? side * 0.34 : dy ? -0.27 : 0;
    b.add(x + ox, y + oy, z + oz, dx + 0.078, dy + 0.078, dz + 0.078, rail, true);
  }
  const rings = Math.max(1, Math.ceil(length / 1.65));
  for (let i = 0; i <= rings; i++) {
    const t = i / rings;
    const at = new Vector3().lerpVectors(from, to, t);
    if (dy) {
      b.add(at.x, at.y, at.z - 0.27, 0.77, 0.095, 0.09, p.muted);
      for (const side of [-1, 1]) b.add(at.x + side * 0.37, at.y, at.z, 0.085, 0.095, 0.58, p.muted);
    } else {
      b.add(at.x, at.y - 0.42, at.z, dx ? 0.13 : 0.79, 0.11, dz ? 0.13 : 0.79, p.muted);
      for (const side of [-1, 1]) b.add(at.x + (dz ? side * 0.37 : 0), at.y - 0.14, at.z + (dx ? side * 0.37 : 0),
        dx ? 0.13 : 0.085, 0.65, dz ? 0.13 : 0.085, p.muted);
    }
  }
}

export function capsule(b: Blocks, p: Palette) {
  const shell = new Group();
  const edge = p.accent.clone().lerp(p.ink, 0.2);
  shell.add(b.figure([
    [0, 0, 0, 0.47, 0.47, 0.67, p.lane],
    [0, 0, -0.36, 0.54, 0.54, 0.19, edge],
    [0, 0, 0.36, 0.54, 0.54, 0.19, edge],
  ], true, true));
  shell.add(b.figure([
    [0, 0.218, 0, 0.33, 0.044, 0.41, p.ink],
    [0, 0.247, 0.045, 0.23, 0.021, 0.035, p.accent],
    [0.217, 0, 0, 0.043, 0.31, 0.42, p.ink],
  ], true));
  return shell;
}
