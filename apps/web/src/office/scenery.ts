import {
  AdditiveBlending, BoxGeometry, BufferGeometry, Color, CylinderGeometry, DataTexture, DoubleSide, DynamicDrawUsage, Float32BufferAttribute,
  Group, InstancedMesh, LinearFilter, Matrix4, MeshBasicMaterial, MeshStandardMaterial, PlaneGeometry, Quaternion, SphereGeometry, Vector3, type Texture,
} from 'three';
import { RoundedBoxGeometry } from 'three/addons/geometries/RoundedBoxGeometry.js';
import type { UiState } from '../model';
import { taskColumns, type OfficeAgent, type OfficeFloor } from './model';
import { workstation } from './workstation';
import type { BenchLayout } from './bench';
import {
  BASE_FLOOR_Y, DESK_MAT_TOP, DESK_TOP, FLOOR_D, FLOOR_W, benchArea, coffeeTable, draftingStools, draftingTable,
  catCushion, catWater, equipmentCabinet, floorPlants, kitchenette, meetingChairs, meetingTable, readingChairs, readingTable, sideWalls, sofa, taskBoard,
} from './floorPlan';
export { FLOOR_D, FLOOR_W } from './floorPlan';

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
  const teal = color('agent-teal');
  const sky = color('agent-sky');
  const violet = color('agent-violet');
  const daylight = back.r * 0.2126 + back.g * 0.7152 + back.b * 0.0722 > 0.4;
  return {
    back, panel, slab, line, ink, muted, accent, mint, daylight,
    // In daylight the ground sits a step below the white labels and pale roofs, so they stand out from it (t-2536).
    stone: slab.clone().lerp(muted, daylight ? 0.34 : 0.12),
    shadow: daylight ? muted.clone().lerp(violet, 0.12) : back,
    foliage: mint.clone().lerp(daylight ? teal : panel, daylight ? 0.12 : 0.15),
    wood: muted.clone().lerp(color('agent-rose'), 0.22).lerp(slab, 0.45),
    water: slab.clone().lerp(teal, daylight ? 0.55 : 0.42),
    lamp: color('agent-amber').lerp(daylight ? panel : ink, 0.15),
    litGlass: sky.clone().lerp(daylight ? panel : accent, daylight ? 0.62 : 0.46),
    porcelain: panel.clone().lerp(ink, daylight ? 0 : 0.52),
    machine: { teal, violet, sky, mint },
    houses: [teal, violet, sky].map((hue) => slab.clone().lerp(hue, daylight ? 0.88 : 0.23)),
    lane: slab.clone().lerp(accent, 0.15),
    suit: ['sky', 'rose', 'violet', 'teal', 'slate'].map((hue) => color(`agent-${hue}`)),
    states: {
      working: color('state-working'), 'needs-you': color('state-needs-you'),
      idle: color('state-idle'), finished: color('state-finished'), unknown: color('state-unknown'),
    } satisfies Record<UiState, Color>,
  };
}

function contactTexture() {
  const size = 32;
  const pixels = new Uint8Array(size * size * 4).fill(255);
  for (let i = 0; i < size * size; i++) {
    const radius = Math.hypot((i % size + 0.5) / size - 0.5, (Math.floor(i / size) + 0.5) / size - 0.5);
    pixels[i * 4 + 3] = 255 * Math.max(0, 1 - radius * 2) ** 2;
  }
  const map = new DataTexture(pixels, size, size);
  map.minFilter = map.magFilter = LinearFilter;
  map.needsUpdate = true;
  return map;
}

function paperWing() {
  // Nose, outside corner and fold; the second face closes the tapered underside.
  return new BufferGeometry().setAttribute('position', new Float32BufferAttribute([
    0, 0, -0.55, 0.41, 0.045, 0.265, 0.032, 0.127, 0.297,
    0, 0, -0.55, 0.029, -0.084, 0.32, 0.032, 0.127, 0.297,
  ], 3));
}

/** Static props share a handful of instance batches, including the baked contact shadows. */
/** Where a part whose colour follows an agent's state landed: its batch and instance, once flushed. */
export interface Slot { batch?: InstancedMesh; index?: number; /** Its own matrix while it is hidden (`Blocks.show`). */ hidden?: Matrix4 }
const NOTHING = new Matrix4().makeScale(0, 0, 0);
export type Surface = 'matte' | 'satin' | 'metal' | 'screen';

export class Blocks {
  private geometry = new BoxGeometry();
  private cylinder = new CylinderGeometry(0.5, 0.5, 1, 8).rotateX(Math.PI / 2);
  private bevel = new RoundedBoxGeometry(1, 1, 1, 1, 0.16);
  private sphere = new SphereGeometry(0.5, 10, 7);
  private wing = paperWing();
  private paper = new MeshBasicMaterial({ side: DoubleSide });
  private round = new CylinderGeometry(0.5, 0.5, 1, 10);
  private shadowGeometry = new PlaneGeometry().rotateX(-Math.PI / 2);
  private shadowTexture = contactTexture();
  private shadowMaterial = new MeshBasicMaterial({ map: this.shadowTexture, transparent: true, opacity: 0.72, depthWrite: false });
  // The same soft falloff as contact shadows. One batch for all lamps and displays.
  private spill = new MeshBasicMaterial({
    map: this.shadowTexture, transparent: true, blending: AdditiveBlending, depthWrite: false, visible: false,
  });
  private conduit = new CylinderGeometry(0.48, 0.48, 1, 8, 1, true);
  private glass = new MeshStandardMaterial({ roughness: 0.14, metalness: 0.10, transparent: true, opacity: 0.22, depthWrite: false });
  private solid = new MeshStandardMaterial({ roughness: 0.90, metalness: 0.0 });
  private satinMat = new MeshStandardMaterial({ roughness: 0.42, metalness: 0.06 });
  private metalMat = new MeshStandardMaterial({ roughness: 0.28, metalness: 0.72 });
  private screenMat = new MeshStandardMaterial({ roughness: 0.16, metalness: 0.14 });
  private light = new MeshBasicMaterial();
  private timber: MeshStandardMaterial;
  private matrix = new Matrix4();
  private opaque: { transform: Matrix4; color: Color }[] = [];
  private satins: typeof this.opaque = [];
  private metals: typeof this.opaque = [];
  private screens: typeof this.opaque = [];
  private glow: typeof this.opaque = [];
  private pipes: typeof this.opaque = [];
  private rounds: typeof this.opaque = [];
  private pools: typeof this.opaque = [];
  private shadows: typeof this.opaque = [];
  private foliage: typeof this.opaque = [];
  private decks: typeof this.opaque = [];
  private batches: InstancedMesh[] = [];
  // Parts whose colour follows an agent's state: where each landed once flushed, so it is painted again in place (no rebuild).
  private slots: { list: { transform: Matrix4; color: Color }[]; index: number; slot: Slot }[] = [];

  // Tree crowns. A large campus (t-6313 step 8) draws them coarser: at that distance a crown is a few pixels, and they are most of its
  // triangles.
  private crownShape: SphereGeometry;

  constructor(oak?: Texture, coarse = false) {
    this.timber = new MeshStandardMaterial({ map: oak ?? null, roughness: 0.76 });
    this.crownShape = coarse ? new SphereGeometry(0.5, 6, 4) : this.sphere;
  }

  deck(x: number, y: number, z: number, w: number, d: number, color: Color) {
    this.decks.push({ transform: new Matrix4().makeScale(w, 1, d).setPosition(x, y, z), color });
  }

  contactShadowBatch(count: number, color: Color) {
    const batch = new InstancedMesh(this.shadowGeometry, this.shadowMaterial, count);
    batch.frustumCulled = false;
    batch.instanceMatrix.setUsage(DynamicDrawUsage);
    for (let i = 0; i < count; i++) batch.setColorAt(i, color);
    this.batches.push(batch);
    return batch;
  }

  crown(x: number, y: number, z: number, w: number, h: number, d: number, color: Color) {
    this.foliage.push({ transform: new Matrix4().makeScale(w, h, d).setPosition(x, y, z), color });
  }

  add(x: number, y: number, z: number, w: number, h: number, d: number, color: Color, glow = false, surface: Surface = 'matte') {
    const transform = new Matrix4().makeScale(w, h, d).setPosition(x, y, z);
    const list = glow
      ? this.glow
      : surface === 'satin' ? this.satins
      : surface === 'metal' ? this.metals
      : surface === 'screen' ? this.screens
      : this.opaque;
    list.push({ transform, color });
  }

  /** As [`add`], keeping where the part lands so [`paint`] can change its colour later. */
  addSlot(x: number, y: number, z: number, w: number, h: number, d: number, color: Color, glow = false, surface: Surface = 'matte'): Slot {
    const list = glow
      ? this.glow
      : surface === 'satin' ? this.satins
      : surface === 'metal' ? this.metals
      : surface === 'screen' ? this.screens
      : this.opaque;
    const slot: Slot = {};
    this.add(x, y, z, w, h, d, color, glow, surface);
    this.slots.push({ list, index: list.length - 1, slot });
    return slot;
  }

  roundProp(x: number, y: number, z: number, w: number, h: number, d: number, color: Color) {
    this.rounds.push({ transform: new Matrix4().makeScale(w, h, d).setPosition(x, y, z), color });
  }

  shade(x: number, y: number, z: number, w: number, d: number, color: Color) {
    this.shadows.push({ transform: new Matrix4().makeScale(w, 1, d).setPosition(x, y, z), color });
  }

  lightPool(x: number, y: number, z: number, width: number, depth: number, color: Color, vertical = false) {
    const transform = new Matrix4().makeScale(width, 1, depth);
    if (vertical) transform.premultiply(new Matrix4().makeRotationX(Math.PI / 2));
    this.pools.push({ transform: transform.setPosition(x, y, z), color });
  }

  setLighting(glow: number) {
    this.spill.visible = glow > 0;
    this.spill.opacity = glow * 0.76;
  }

  addPipe(from: Vector3, to: Vector3, color: Color) {
    const axis = to.clone().sub(from);
    const length = axis.length();
    const center = from.clone().lerp(to, 0.5);
    const orientation = new Quaternion().setFromUnitVectors(new Vector3(0, 1, 0), axis.normalize());
    this.pipes.push({ transform: new Matrix4().compose(center, orientation, new Vector3(1, length, 1)), color });
  }

  flush(group: Group) {
    for (const [parts, material, geometry, castShadow, receiveShadow] of [
      [this.opaque, this.solid, this.geometry, true, true],
      [this.satins, this.satinMat, this.geometry, true, true],
      [this.metals, this.metalMat, this.geometry, true, true],
      [this.screens, this.screenMat, this.geometry, false, true],
      [this.glow, this.light, this.geometry, false, true],
      [this.rounds, this.solid, this.round, true, true],
      [this.pools, this.spill, this.shadowGeometry, false, false],
      [this.shadows, this.shadowMaterial, this.shadowGeometry, false, false],
      [this.pipes, this.glass, this.conduit, false, false],
      [this.foliage, this.solid, this.crownShape, true, true],
      [this.decks, this.timber, this.shadowGeometry, true, true],
    ] as const) {
      if (!parts.length) continue;
      const batch = new InstancedMesh(geometry, material, parts.length);
      batch.castShadow = castShadow;
      batch.receiveShadow = receiveShadow;
      parts.forEach(({ transform, color }, i) => { batch.setMatrixAt(i, transform); batch.setColorAt(i, color); });
      for (const s of this.slots) {
        if (s.list !== parts) continue;
        s.slot.batch = batch;
        s.slot.index = s.index;
        if (s.slot.hidden) {
          batch.getMatrixAt(s.index, s.slot.hidden);
          batch.setMatrixAt(s.index, NOTHING);
        }
      }
      this.slots = this.slots.filter((s) => s.list !== parts);
      this.batches.push(batch);
      group.add(batch);
      parts.length = 0;
    }
  }

  /** A part's new colour, in place (an agent's state changed): one instance colour, no geometry rebuilt. */
  paint(slot: Slot, color: Color) {
    if (!slot.batch || slot.index === undefined) return;
    slot.batch.setColorAt(slot.index, color);
    if (slot.batch.instanceColor) slot.batch.instanceColor.needsUpdate = true;
  }

  /** Shows or hides a part in place (t-6313 step 11): hidden, it is scaled to nothing and keeps its matrix to come back. Before the
   *  flush it is only marked. */
  show(slot: Slot, shown: boolean) {
    if (shown === !slot.hidden) return;
    const { batch, index } = slot;
    if (!batch || index === undefined) {
      slot.hidden = shown ? undefined : new Matrix4();
      return;
    }
    if (shown) {
      batch.setMatrixAt(index, slot.hidden!);
      slot.hidden = undefined;
    } else {
      slot.hidden = new Matrix4();
      batch.getMatrixAt(index, slot.hidden);
      batch.setMatrixAt(index, NOTHING);
    }
    batch.instanceMatrix.needsUpdate = true;
  }

  // Moving models get their own small instance batch and share the scene's geometry and materials.
  figure(parts: readonly (readonly [number, number, number, number, number, number, Color])[], glow = false, shape: 'box' | 'cylinder' | 'bevel' | 'sphere' = 'box') {
    const geometry = { box: this.geometry, cylinder: this.cylinder, bevel: this.bevel, sphere: this.sphere }[shape];
    const instance = new InstancedMesh(geometry, glow ? this.light : this.solid, parts.length);
    instance.castShadow = !glow;
    instance.receiveShadow = !glow;
    parts.forEach(([x, y, z, w, h, d, color], i) => {
      instance.setMatrixAt(i, this.matrix.makeScale(w, h, d).setPosition(x, y, z));
      instance.setColorAt(i, color);
    });
    this.batches.push(instance);
    return instance;
  }

  foldedWing(color: Color, side: number) {
    const wing = new InstancedMesh(this.wing, this.paper, 1);
    // Flip in object space so the faces keep the same material on both folds.
    wing.scale.x = side;
    wing.setColorAt(0, color);
    this.batches.push(wing);
    return wing;
  }

  dispose() {
    this.batches.forEach((batch) => batch.dispose());
    this.batches.length = 0;
    this.geometry.dispose();
    this.cylinder.dispose();
    this.bevel.dispose();
    this.sphere.dispose();
    if (this.crownShape !== this.sphere) this.crownShape.dispose();
    this.timber.dispose();
    this.wing.dispose();
    this.paper.dispose();
    this.round.dispose();
    this.shadowGeometry.dispose();
    this.shadowTexture.dispose();
    this.shadowMaterial.dispose();
    this.spill.dispose();
    this.conduit.dispose();
    this.glass.dispose();
    this.solid.dispose();
    this.satinMat.dispose();
    this.metalMat.dispose();
    this.screenMat.dispose();
    this.light.dispose();
  }
}

export const LEVEL_H = 3.65;

export function plants(b: Blocks, p: Palette, x: number, y: number, z: number, scale = 1) {
  const leaf = p.foliage;
  b.shade(x + 0.15 * scale, y + 0.026, z + 0.13 * scale, 2.2 * scale, 1.8 * scale, p.shadow);
  b.roundProp(x, y + 0.14 * scale, z, 0.61 * scale, 0.28 * scale, 0.61 * scale, p.stone);
  b.roundProp(x, y + 0.28 * scale, z, 0.7 * scale, 0.09 * scale, 0.7 * scale, p.muted);
  b.roundProp(x, y + 0.325 * scale, z, 0.59 * scale, 0.03 * scale, 0.59 * scale, p.line);
  b.add(x, y + 0.58 * scale, z, 0.115 * scale, 0.65 * scale, 0.12 * scale, p.wood);
  const crowns = [[0, 1.33, 0, 0.64], [-0.24, 1.10, 0.03, 0.58], [0.19, 1.19, 0.17, 0.63],
    [0.24, 1.07, -0.19, 0.54], [-0.04, 1.13, -0.22, 0.57], [-0.06, 1.53, -0.07, 0.43]] as const;
  const shaded = leaf.clone().lerp(p.panel, 0.26);
  const tipped = leaf.clone().lerp(p.porcelain, 0.20);
  crowns.forEach(([dx, dy, dz, w], i) => {
    b.crown(x + dx * scale, y + dy * scale, z + dz * scale, w * scale, w * scale * 0.84, w * scale,
      i > 2 ? tipped : shaded);
  });
}

/** What a floor's light strips say: amber when an agent there needs you, the working colour while one works, else the building's own. */
export type FloorSignal = 'needs-you' | 'working' | 'calm';
export type FloorPaint = (signal: FloorSignal, dimmed?: boolean) => void;
export function floorSignal(agents: readonly OfficeAgent[]): FloorSignal {
  if (agents.some((agent) => agent.state === 'needs-you')) return 'needs-you';
  return agents.some((agent) => agent.state === 'working') ? 'working' : 'calm';
}

/** A floor; what it returns paints its light strips again in place when the [`floorSignal`] of its agents changes (an offline floor
 *  keeps its grey). */
/** `bench` (t-6313 step 9): the floor's agents past its desks stand at a hot-desk bench in place of the meeting table. */
export function officeFloor(
  b: Blocks, p: Palette, origin: Vector3, floor: OfficeFloor | undefined, deskCount: number, online: boolean, selected: boolean, facade: Color,
  bench?: BenchLayout,
): FloorPaint {
  const { x, y, z } = origin;
  const calm = online ? facade.clone().lerp(p.accent, 0.39) : p.states.idle;
  const signalColor = (signal: FloorSignal) => signal === 'calm' || !online ? calm : p.states[signal];
  const signal = floor && online ? floorSignal(floor.agents) : 'calm';
  const strip = signalColor(signal);
  const shadedAmber = p.states['needs-you'].clone().multiplyScalar(0.78);
  const interiorGlass = online ? facade.clone().lerp(p.litGlass, 0.56) : (p.daylight ? p.ink : p.back);
  const strips: Slot[] = [];
  const windows: Slot[] = [];
  const block = (dx: number, dy: number, dz: number, w: number, h: number, d: number, color: Color, glow = false) =>
    b.add(x + dx, y + dy, z + dz, w, h, d, color, glow);
  const stripBlock = (dx: number, dy: number, dz: number, w: number, h: number, d: number, color: Color) =>
    strips.push(b.addSlot(x + dx, y + dy, z + dz, w, h, d, color, online));
  block(0, -0.245, 0, FLOOR_W, 0.49, FLOOR_D, p.line);
  block(0, -0.045, 0, FLOOR_W + 0.08, 0.11, FLOOR_D + 0.07, facade);
  block(0, 0.014, 0, FLOOR_W - 0.19, 0.045, FLOOR_D - 0.18, p.stone);
  block(0, -0.196, 5.075, 12.35, 0.22, 0.061, facade, online);
  if (selected && online) block(0, -0.276, 5.099, 11.46, 0.035, 0.043, p.porcelain, online);
  // Thick enough to read from the campus: the floor's state at a glance.
  else stripBlock(0, -0.25, 5.11, 11.46, 0.15, 0.08, strip);
  for (const near of [-1, 1]) {
    block(near * 5.95, -0.23, 5.10, 0.30, 0.53, 0.16, p.muted);
    block(near * 6.09, 0.48, near < 0 ? -0.3 : 0.25, 0.13, 0.1, near < 0 ? 8.31 : 9.41, p.muted);
    for (const post of [-4.25, -2.02, 0.34, 2.45, near < 0 ? 3.78 : 4.85]) block(near * 6.09, 0.23, post, 0.115, 0.47, 0.113, facade);
    block(near * 5.96, 1.10, -4.82, 0.35, 2.2, 0.39, facade);
  }

  // The cutaway keeps a real facade at the back and low railings on the open sides.
  block(0, 0.35, -4.94, 12.26, 0.70, 0.13, facade);
  block(0, 1.37, -4.935, 12.25, 1.53, 0.14, p.back.clone().lerp(facade, 0.55));
  block(0, 2.19, -4.895, 12.34, 0.30, 0.42, facade, online);
  block(0, 2.113, -4.734, 11.78, 0.042, 0.028, p.porcelain, online);
  for (let bay = -5; bay <= 5; bay++) {
    const bx = bay * 1.07;
    block(bx, 1.43, -4.852, 0.91, 1.19, 0.052, interiorGlass);
    if (online && !selected && bay % 3 === 0) {
      const pane = b.addSlot(x + bx, y + 1.43, z - 4.822, 0.88, 1.15, 0.006, p.lamp, true);
      b.show(pane, signal !== 'calm');
      windows.push(pane);
    }
    stripBlock(bx, 1.05, -4.814, 0.86, 0.11, 0.042, strip);
    block(bx + 0.477, 1.42, -4.786, 0.073, 1.47, 0.112, facade);
    if (selected) {
      // A shallow skyline behind the transom, clear of the live status strip.
      for (let i = 0; i < 3; i++) {
        const height = 0.21 + ((bay + 5 + i * 3) % 5) * 0.083;
        const dx = bx + (i - 1) * 0.29;
        block(dx, 1.11 + height / 2, -4.822, 0.29, height, 0.012, i === 1 ? p.lane : facade);
        block(dx, 1.025 + height, -4.811, 0.14, 0.025, 0.012, online ? p.litGlass : p.stone, online);
      }
      block(bx, 1.69, -4.817, 0.84, 0.021, 0.028, p.stone);
      block(bx - 0.28, 1.828, -4.817, 0.045, 0.21, 0.018, online ? p.litGlass : facade);
    }
  }

  const timber = online ? p.wood.clone().lerp(p.lamp, 0.22).lerp(p.porcelain, 0.18) : p.shadow;
  b.deck(x, y + 0.069, z, 12.02, 9.68, timber);
  block(1.0, 0.075, 0.07, 0.90, 0.021, 8.29, facade.clone().lerp(p.slab, 0.72));
  for (const edge of [0.58, 1.43]) block(edge, 0.091, 0.07, 0.026, 0.011, 8.18, p.porcelain.clone().lerp(p.stone, 0.66));
  block(3.96, 0.085, 0.46, 3.75, 0.038, 3.53, facade);
  block(3.96, 0.105, 0.46, 3.48, 0.02, 3.27, facade.clone().lerp(p.stone, 0.47));

  // Kanban cards retain their real status and counts at every zoom; only the floor itself draws the cards one by one.
  const taskColors = [p.muted, p.states.working, p.accent, p.states.finished];
  block(taskBoard.x, 0.94, -4.51, taskBoard.width, 1.7, 0.21, p.stone);
  block(3.42, 0.99, -4.374, 4.29, 1.49, 0.07, p.panel);
  block(3.42, 0.24, -4.313, 4.33, 0.10, 0.22, facade);
  taskColumns.forEach((status, i) => {
    const column = 1.86 + i * 1.03;
    const color = taskColors[i]!;
    block(column, 1.62, -4.32, 0.88, 0.076, 0.031, color, online);
    if (i > 0) block(column - 0.515, 0.88, -4.33, 0.034, 1.31, 0.031, p.line);
    const shown = Math.min(4, floor?.tasks.filter((task) => task.status === status).length ?? 0);
    // From the campus or a building, card lines are texture below reading size (t-2536): one plain block a column, as tall as its
    // cards would stand, keeps only the column's count and colour.
    if (!selected) {
      if (shown) block(column, 1.37 - (shown - 1) * 0.1225, -4.317, 0.73, 0.175 + (shown - 1) * 0.245, 0.042, color);
      return;
    }
    for (let j = 0; j < shown; j++) {
      const row = 1.37 - j * 0.245;
      block(column, row, -4.317, 0.73, 0.175, 0.042, color);
      block(column - 0.065, row + 0.033, -4.285, 0.43, 0.018, 0.018, p.panel);
      block(column - 0.18, row - 0.031, -4.283, 0.21, 0.017, 0.023, p.panel);
    }
  });

  // Furnish the lounge, meeting area and kitchenette even when the room has no agent.
  b.shade(x + 4.06, y + 0.12, z + 0.58, 4.19, 3.45, p.shadow);
  if (bench?.tables.length) hotDesks(block, p, facade, bench);
  else {
    for (const dx of [3.2, 4.71]) block(dx, 0.39, 0.4, 0.21, 0.64, 0.95, p.line);
    block(meetingTable.x, 0.715, meetingTable.z, meetingTable.width, 0.15, meetingTable.depth, p.wood);
    block(3.95, 0.793, 0.4, 2.63, 0.027, 1.42, p.wood.clone().lerp(p.porcelain, 0.18));
    for (const { x: chair, z: cz, side } of meetingChairs) {
      block(chair, 0.42, cz, 0.59, 0.18, 0.59, facade);
      block(chair, 0.67, cz + side * 0.23, 0.57, 0.43, 0.13, facade);
      block(chair, 0.21, cz, 0.15, 0.32, 0.15, p.muted);
      block(chair, 0.115, cz, 0.52, 0.065, 0.11, p.line);
    }
  }
  block(sofa.x, 0.227, sofa.z, 2.67, 0.32, 0.95, facade);
  block(4.37, 0.633, 4.24, 2.67, 0.57, 0.25, facade);
  for (const dx of [3.14, 5.60]) block(dx, 0.474, 3.86, 0.24, 0.58, 0.99, facade);
  for (const dx of [3.62, 4.37, 5.12]) block(dx, 0.438, 3.845, 0.7, 0.18, 0.76, facade.clone().lerp(p.porcelain, 0.24));
  b.roundProp(x + coffeeTable.x, y + 0.35, z + coffeeTable.z, coffeeTable.width, 0.10, coffeeTable.depth, p.wood);
  b.roundProp(x + 4.32, y + 0.187, z + 2.68, 0.16, 0.23, 0.16, p.muted);

  block(-3.66, 0.48, -4.36, 4.48, 0.88, 0.85, facade);
  block(kitchenette.x, 0.949, kitchenette.z, kitchenette.width, 0.11, 0.93, p.wood);
  for (let i = 0; i < 5; i++) {
    block(-5.43 + i * 0.89, 0.48, -3.917, 0.81, 0.73, 0.035, facade.clone().lerp(p.stone, 0.42));
    block(-5.41 + i * 0.89, 0.72, -3.881, 0.25, 0.048, 0.04, p.porcelain);
  }
  block(-4.76, 1.23, -4.36, 0.56, 0.49, 0.47, p.back);
  block(-4.76, 1.34, -4.113, 0.4, 0.14, 0.032, p.muted);
  block(-2.51, 1.03, -4.24, 0.64, 0.068, 0.42, p.muted);
  block(-2.52, 1.15, -4.45, 0.078, 0.23, 0.077, p.porcelain);
  if (deskCount <= 6) {
    // When the back row is unused, the alcove is furnished as a studio for planning.
    block(-3.48, 0.079, -2.225, 4.41, 0.023, 1.54, facade.clone().lerp(p.slab, 0.52));
    for (const dx of [-4.81, -2.18]) {
      block(dx, 0.40, -2.45, 0.14, 0.64, 0.58, p.muted);
      block(dx, 0.082, -2.45, 0.52, 0.081, 0.52, p.line);
    }
    block(draftingTable.x, 0.758, draftingTable.z, draftingTable.width, 0.16, draftingTable.depth, p.wood);
    block(-3.48, 0.846, -2.42, 1.42, 0.026, 0.58, p.porcelain);
    for (const note of [-0.42, -0.14, 0.26, 0.49]) block(-3.48 + note, 0.869, -2.43 + (note % 0.21), 0.134, 0.025, 0.17, facade);
    for (const stool of draftingStools) {
      b.roundProp(x + stool.x, y + 0.469, z + stool.z, stool.width, 0.11, stool.depth, facade);
      b.roundProp(x + stool.x, y + 0.263, z + stool.z, 0.14, 0.38, 0.14, p.muted);
    }
  }
  if (deskCount <= 3) {
    // The vacant middle row becomes a place to read without changing anyone's desk location.
    block(-3.9, 0.081, 0.23, 3.63, 0.021, 1.68, facade.clone().lerp(p.slab, 0.62));
    for (const { x: dx } of readingChairs) {
      block(dx, 0.343, 0.19, 0.78, 0.36, 0.81, facade);
      block(dx, 0.615, -0.12, 0.83, 0.51, 0.22, facade);
      block(dx, 0.555, 0.14, 0.56, 0.12, 0.57, facade.clone().lerp(p.porcelain, 0.25));
    }
    b.roundProp(x + readingTable.x, y + 0.35, z + readingTable.z, readingTable.width, 0.09, readingTable.depth, p.wood);
    b.roundProp(x - 3.94, y + 0.205, z + 0.38, 0.15, 0.29, 0.15, p.muted);
    block(-3.93, 0.408, 0.39, 0.28, 0.045, 0.23, p.porcelain);
  }
  const cabinet = equipmentCabinet;
  block(cabinet.x, 0.535, cabinet.z, cabinet.width, 0.94, cabinet.depth, p.lane);
  block(cabinet.x, 1.023, cabinet.z, cabinet.width, 0.055, cabinet.depth, p.wood);
  if (selected) {
    roomDetails(b, p, origin, block, facade, deskCount, online, !bench?.tables.length);
    catNook(b, p, origin, facade);
  }
  for (const plant of floorPlants) plants(b, p, x + plant.x, y + 0.08, z + plant.z, plant.scale);
  return (next, dimmed) => {
    if (!online) return;
    const color = next === 'needs-you' && dimmed ? shadedAmber : signalColor(next);
    for (const slot of strips) b.paint(slot, color);
    for (const pane of windows) b.show(pane, next !== 'calm');
  };
}

function catNook(b: Blocks, p: Palette, { x, y, z }: Vector3, facade: Color) {
  const bed = facade.clone().lerp(p.wood, 0.41);
  const seam = bed.clone().lerp(p.porcelain, 0.33);
  b.roundProp(x + catCushion.x, y + 0.076, z + catCushion.z, 1.03, 0.023, 0.94, bed);
  b.roundProp(x + catCushion.x, y + 0.0885, z + catCushion.z, 0.89, 0.008, 0.80, seam);
  b.roundProp(x + catCushion.x, y + 0.090, z + catCushion.z, 0.84, 0.006, 0.75, bed);
  for (const [dx, dz, w] of [[0, 0.08, 0.12], [-0.06, -0.035, 0.048], [0, -0.052, 0.048], [0.06, -0.035, 0.048]] as const) {
    b.roundProp(x + catCushion.x + dx + 0.22, y + 0.0935, z + catCushion.z + dz, w, 0.002, w * 0.80, seam);
  }
  b.roundProp(x + catWater.x, y + 0.127, z + catWater.z, catWater.width, 0.105, catWater.depth, p.porcelain);
  b.roundProp(x + catWater.x, y + 0.182, z + catWater.z, 0.245, 0.012, 0.245, p.water);
  b.add(x + catWater.x - 0.038, y + 0.190, z + catWater.z - 0.021, 0.083, 0.006, 0.010, p.litGlass);
}

/** The table height of a hot-desk bench, as a share of its figures' height (crowdDots.ts): a standing figure's waist. */
export const BENCH_TABLE_HEIGHT = 0.75;

/** t-6313 step 9: the meeting corner as a hot-desk bench: a mat and long low tables, which the bench's figures (scene.ts) stand at. */
function hotDesks(
  block: (x: number, y: number, z: number, w: number, h: number, d: number, color: Color, glow?: boolean) => void,
  p: Palette, facade: Color, { tables, scale }: BenchLayout,
) {
  block(benchArea.x, DESK_MAT_TOP - 0.0105, benchArea.z, benchArea.width, 0.021, benchArea.depth, facade.clone().lerp(p.slab, 0.52));
  const top = DESK_MAT_TOP + BENCH_TABLE_HEIGHT * scale;
  for (const table of tables) {
    block(table.x, top - 0.02, table.z, table.width, 0.04, table.depth, p.wood);
    for (const side of [-1, 1]) {
      block(table.x + side * (table.width / 2 - 0.09), DESK_MAT_TOP + (top - 0.04 - DESK_MAT_TOP) / 2, table.z, 0.06,
        top - 0.04 - DESK_MAT_TOP, table.depth * 0.7, p.line);
    }
  }
}

function roomDetails(
  b: Blocks, p: Palette, { x, y, z }: Vector3,
  block: (x: number, y: number, z: number, w: number, h: number, d: number, color: Color, glow?: boolean) => void,
  facade: Color, deskCount: number, online: boolean, meeting: boolean,
) {
  const wool = facade.clone().lerp(p.porcelain, 0.22);
  const groove = p.wood.clone().lerp(p.line, 0.44);
  const hardware = p.muted.clone().lerp(p.porcelain, 0.23);

  // Runners, rug borders, and the lift threshold stay flush with the floor.
  for (const edge of [-1, 1]) {
    block(3.96 + edge * 1.67, 0.119, 0.46, 0.047, 0.008, 3.15, wool);
    block(3.96, 0.119, 0.46 + edge * 1.55, 3.34, 0.008, 0.046, wool);
  }
  block(-2.87, 0.074, 4.54, 5.94, 0.012, 0.42, facade.clone().lerp(p.stone, 0.55));
  for (const end of [-1, 1]) block(-2.87, 0.084, 4.54 + end * 0.19, 5.94, 0.01, 0.024, hardware);
  for (let i = 0; i < 7; i++) block(-5.84 + i * 0.085, 0.091, 4.54, 0.039, 0.014, 0.36, p.porcelain);

  // Workroom equipment, patch panels and books.
  for (let bay = 0; bay < 2; bay++) {
    const bx = equipmentCabinet.x + (bay - 0.5) * 0.62;
    block(bx, 0.537, -4.314, 0.55, 0.75, 0.025, p.back);
    for (let row = 0; row < 4; row++) {
      const by = 0.285 + row * 0.142;
      block(bx, by, -4.298, 0.51, 0.104, 0.023, p.stone);
      for (let slot = 0; slot < 4; slot++) block(bx - 0.13 + slot * 0.073, by, -4.28, 0.037, 0.021, 0.013, p.line);
      block(bx + 0.17, by, -4.278, 0.029, 0.03, 0.012, online ? p.mint : p.muted, online);
    }
  }
  for (let book = 0; book < 4; book++)
    block(-0.88 + book * 0.132, 1.205 - (book % 3) * 0.026, -4.52, 0.098, 0.30 - (book % 3) * 0.051, 0.235, p.houses[book % p.houses.length]!);

  // Coffee bar, tiled backsplash, gooseneck tap and open shelf.
  for (let tile = 0; tile < 13; tile++) {
    for (let row = 0; row < 2; row++)
      block(-5.70 + tile * 0.335, 1.102 + row * 0.182, -4.796, 0.32, 0.166, 0.035, row ? p.stone : p.panel);
  }
  block(-4.76, 1.24, -4.068, 0.43, 0.21, 0.051, p.lane);
  block(-4.76, 1.086, -4.04, 0.50, 0.035, 0.25, hardware);
  b.roundProp(x - 4.78, y + 1.165, z - 4.01, 0.13, 0.139, 0.13, p.porcelain);
  for (const dx of [-5.46, -4.19, -3.92])
    b.roundProp(x + dx, y + 1.10, z - 4.15, 0.16, 0.19, 0.16, wool);
  block(-2.52, 1.253, -4.36, 0.077, 0.058, 0.225, p.porcelain);
  block(-2.52, 1.221, -4.245, 0.077, 0.078, 0.065, p.porcelain);
  block(-3.67, 1.577, -4.647, 2.31, 0.115, 0.47, p.wood);
  block(-3.67, 1.515, -4.53, 2.17, 0.024, 0.026, p.porcelain, online);
  for (let i = 0; i < 6; i++)
    block(-4.53 + i * 0.255, 1.75 + (i % 3) * 0.04, -4.62, 0.153, 0.23 + (i % 3) * 0.08, 0.19, p.houses[i % p.houses.length]!);

  // Upholstery, cups and paper around the meeting table.
  for (const dx of [3.15, 3.80, 4.93, 5.57]) {
    block(dx, 0.814, 3.65, 0.23, 0.27, 0.16, wool);
    block(dx, 0.80, 3.566, 0.18, 0.020, 0.014, p.porcelain);
  }
  for (const dx of [3.78, 4.05, 4.32, 4.59, 4.86])
    block(dx, 0.272, 4.34, 0.076, 0.29, 0.055, groove);
  block(4.21, 0.417, 2.67, 0.35, 0.032, 0.29, p.houses[1]!);
  block(4.23, 0.442, 2.68, 0.33, 0.021, 0.26, p.porcelain);
  b.roundProp(x + 4.57, y + 0.474, z + 2.71, 0.105, 0.148, 0.105, wool);
  if (meeting) {
    block(3.42, 0.825, 0.79, 0.54, 0.034, 0.34, p.porcelain);
    block(3.35, 0.849, 0.81, 0.21, 0.017, 0.027, p.lane);
    b.roundProp(x + 4.77, y + 0.865, z + 0.85, 0.13, 0.12, 0.13, p.porcelain);

    // Keep the iguana on the sand, beside the rocks.
    block(4.24, 0.828, 0.18, 1.48, 0.05, 0.72, p.foliage.clone().lerp(p.stone, 0.47));
    block(4.24, 0.856, 0.18, 1.37, 0.014, 0.64, p.wood.clone().lerp(p.porcelain, 0.45));
    b.roundProp(x + 4.85, y + 0.899, z - 0.065, 0.24, 0.093, 0.22, p.stone);
    b.roundProp(x + 4.86, y + 0.881, z + 0.40, 0.18, 0.067, 0.19, p.stone);
  }
  if (deskCount <= 6) {
    for (const dx of [-4.65, -2.41]) {
      block(dx, 0.88, -2.50, 0.41, 0.07, 0.40, p.houses[1]!);
      block(dx + 0.021, 0.921, -2.50, 0.35, 0.024, 0.36, p.porcelain);
    }
  }
  if (deskCount <= 3) {
    for (const { x: dx } of readingChairs) {
      block(dx, 0.56, 0.36, 0.50, 0.046, 0.34, wool);
      block(dx, 0.73, 0.015, 0.61, 0.30, 0.095, wool);
    }
  }
}

// Only the walk camera sees beyond the cutaway. Two rows of rooftops move at
// different rates as the visitor walks. The screen material takes the scene light
// without casting shadows into the room. Only the window lights are unlit.
function skyline(b: Blocks, p: Palette) {
  const haze = p.litGlass.clone().lerp(p.back, p.daylight ? 0.28 : 0.74);
  const wall = p.lane.clone().lerp(p.shadow, p.daylight ? 0.74 : 0.46);
  const cool = wall.clone().lerp(p.litGlass, 0.38);
  const warm = wall.clone().lerp(p.lamp, 0.58);
  for (const side of [-1, 0, 1]) {
    // Side windows face ±X, the open front faces +Z.
    const add = (distance: number, along: number, y: number, w: number, h: number, depth: number, color: Color, glow = false) =>
      side ? b.add(side * distance, y, along, depth, h, w, color, glow, 'screen')
        : b.add(along, y, distance, w, h, depth, color, glow, 'screen');
    for (let i = 0; i < 17; i++) {
      const seed = i * 7 + side + 1;
      const farTop = 2.2 + ((seed * 3 + i * i) % 11) * 0.32;
      add(26, (i - 8) * 3.2, farTop / 2 - 4, 3.23, farTop + 8, 1 + (seed % 3) * 0.3, haze);
      const z = (i - 8) * 1.94;
      const top = 0.55 + (seed % 4) * 0.78;
      const distance = 15 + seed % 3;
      add(distance, z, top / 2 - 4, 1.86, top + 8, 1.5, wall);
      if (seed % 3 === 0) add(distance, z - 0.21, top + 0.16, 0.76, 0.32, 0.82, wall);
      for (let row = 0; row < 3; row++) {
        const offset = (seed + row) % 3;
        add(distance - 0.76, z + (offset - 1) * 0.38, top - 0.36 - row * 0.48,
          offset === 1 ? 1.24 : 0.52, 0.11, 0.03, (seed + row) % 5 ? cool : warm, true);
      }
    }
  }
}

/** The cutaway closes overhead only when the visitor is inside it. */
export function roomInterior(b: Blocks, p: Palette) {
  skyline(b, p);
  const ceiling = p.stone.clone().lerp(p.porcelain, p.daylight ? 0.54 : 0.30);
  const frame = p.stone.clone().lerp(p.lane, 0.31);
  const y = BASE_FLOOR_Y;
  b.add(0, y + 2.92, 0, FLOOR_W, 0.25, FLOOR_D, ceiling);
  b.add(0, y + 2.54, -4.92, FLOOR_W - 0.08, 0.70, 0.16, frame, false, 'metal');
  for (const z of [-3.88, -2.02, -0.16, 1.70, 3.56]) {
    b.add(0, y + 2.787, z, FLOOR_W - 0.21, 0.022, 0.035, frame, false, 'metal');
  }
  // Oak acoustic fins flank the aisle, above the light diffusers.
  const oak = p.wood.clone().lerp(p.lamp, 0.18);
  for (const center of [-2.04, 2.52]) {
    for (let i = -3; i <= 3; i++) b.add(center + i * 0.16, y + 2.743, 0, 0.075, 0.09, 9.46, oak);
  }
  for (const x of [-4.56, 0.90, 4.12]) {
    b.add(x, y + 2.77, -0.02, 0.33, 0.14, 8.92, frame, false, 'metal');
    for (const z of [-3.23, -0.99, 1.24, 3.47]) {
      b.add(x, y + 2.688, z, 0.18, 0.047, 1.48, p.porcelain, true);
    }
  }
  for (const { x, z, width, depth, side } of sideWalls) {
    b.add(x, y + 0.31, z, 0.15, 0.55, depth, frame, false, 'metal');
    b.add(x, y + 2.48, 0, width, 0.74, FLOOR_D - 0.14, frame, false, 'metal');
    b.add(x - side * 0.043, y + 0.603, z, 0.24, 0.055, depth, p.wood);
    b.add(x, y + 1.92, z, width, 0.042, depth, frame, false, 'metal');
    for (const z of [-4.77, -2.35, 0.02, 2.37, side < 0 ? 3.78 : 4.76]) b.add(x, y + 1.38, z, 0.16, 1.65, 0.12, frame, false, 'metal');
  }
  b.add(0, y + 2.65, 4.87, FLOOR_W - 0.19, 0.24, 0.21, frame, false, 'metal');
}

/** A desk; what it returns paints its state colours again in place when the agent's state changes. */
export function desk(b: Blocks, p: Palette, at: Vector3, agent: OfficeAgent, online: boolean, detail: boolean): (state: OfficeAgent['state']) => void {
  const { x, y, z } = at;
  const status = online ? p.states[agent.state] : p.states.idle;
  // The desk mat and front status bar carry the state: active/needs-you states read clearly even from campus distance.
  const mat = (color: Color, state: OfficeAgent['state']) => {
    const active = state === 'working' || state === 'needs-you';
    return color.clone().lerp(p.slab, active ? (p.daylight ? 0.56 : 0.72) : (p.daylight ? 0.78 : 0.90));
  };
  b.shade(x + 0.13, y + 0.086, z - 0.06, 2.92, 3.59, p.shadow);
  const tint = b.addSlot(x, y + DESK_MAT_TOP - 0.026 / 2, z + 0.07, 1.72, 0.026, 1.43, mat(status, agent.state));
  b.add(x, y + 0.69, z + DESK_TOP.z, DESK_TOP.width, 0.14, DESK_TOP.depth, p.wood, false, 'satin');
  b.add(x, y + 0.767, z + DESK_TOP.z, 1.71, 0.03, 0.90, p.wood.clone().lerp(p.porcelain, 0.19), false, 'satin');
  const frontStrip = b.addSlot(x, y + 0.768, z + DESK_TOP.z + 0.44, 1.56, 0.028, 0.045, status, online, 'screen');
  b.add(x + 0.61, y + 0.367, z - 0.71, 0.42, 0.67, 0.70, p.lane, false, 'metal');
  b.add(x + 0.61, y + 0.50, z - 0.333, 0.35, 0.04, 0.045, p.muted, false, 'metal');
  b.add(x - 0.70, y + 0.34, z - 0.72, 0.09, 0.68, 0.73, p.line, false, 'metal');
  const { marks: lines, tick } = workstation(b, p, at, agent, status, online, detail);
  const showTick = (state: OfficeAgent['state']) => { for (const part of tick) b.show(part, state === 'finished'); };
  showTick(agent.state);
  // A working screen lights behind the glyphs. The same instance goes dark when work stops.
  const lit = online && !detail ? b.addSlot(x - 0.12, y + 1.18, z - 0.958, 0.88, 0.40, 0.01, p.litGlass, true) : undefined;
  if (lit) b.show(lit, agent.state === 'working');
  b.add(x - 0.11, y + 0.806, z - 0.33, 0.56, 0.047, 0.171, p.line, false, 'satin');
  b.add(x + 0.34, y + 0.81, z - 0.335, 0.108, 0.056, 0.14, p.porcelain, false, 'satin');
  if (detail) b.roundProp(x + 0.64, y + 0.791, z - 0.63, 0.20, 0.018, 0.20, p.lane);
  b.roundProp(x + 0.64, y + 0.886, z - 0.63, 0.14, 0.208, 0.14, p.porcelain);
  b.roundProp(x + 0.64, y + 0.991, z - 0.63, 0.112, 0.004, 0.112, p.wood.clone().lerp(p.line, 0.68));
  // A low stool tucks under the standing desk and leaves its approach free.
  b.roundProp(x - 0.19, y + 0.386, z - 0.535, 0.53, 0.12, 0.53, p.lane);
  b.roundProp(x - 0.19, y + 0.225, z - 0.535, 0.12, 0.29, 0.12, p.muted);
  b.roundProp(x - 0.19, y + 0.113, z - 0.535, 0.47, 0.062, 0.47, p.line);
  if (detail) {
    // A squared mug handle, a split mouse and a space bar face the visitor.
    for (const h of [0.85, 0.95]) b.add(x + 0.732, y + h, z - 0.63, 0.058, 0.018, 0.027, p.porcelain);
    b.add(x + 0.759, y + 0.90, z - 0.63, 0.018, 0.108, 0.027, p.porcelain);
    b.add(x + 0.34, y + 0.84, z - 0.365, 0.012, 0.009, 0.062, p.muted);
    b.add(x - 0.11, y + 0.835, z - 0.27, 0.21, 0.016, 0.024, p.muted);
    for (let i = 0; i < 7; i++) {
      b.add(x - 0.32 + i * 0.069, y + 0.835, z - 0.366, 0.043, 0.016, 0.039, p.muted);
      b.add(x - 0.32 + i * 0.069, y + 0.835, z - 0.305, 0.043, 0.016, 0.039, p.muted);
    }
    for (const row of [0.26, 0.38, 0.59])
      b.add(x + 0.61, y + row, z - 0.356, 0.37, 0.017, 0.024, p.muted);
    // Keep the notebook clear of the lamp base and the shell's computer.
    b.add(x - 0.65, y + 0.797, z - 0.51, 0.25, 0.033, 0.34, p.litGlass);
    b.add(x - 0.65, y + 0.819, z - 0.51, 0.23, 0.022, 0.31, p.porcelain);
    b.add(x - 0.723, y + 0.831, z - 0.51, 0.014, 0.006, 0.32, p.lane);
    b.add(x - 0.485, y + 0.798, z - 0.51, 0.024, 0.03, 0.28, p.muted);
  }
  return (state) => {
    if (!online) return;
    const now = p.states[state];
    b.paint(tint, mat(now, state));
    b.paint(frontStrip, now);
    for (const line of lines) b.paint(line, now);
    showTick(state);
    if (lit) b.show(lit, state === 'working');
  };
}

export function iguana(b: Blocks, p: Palette) {
  const color = p.mint;
  const stripe = p.foliage.clone().lerp(p.ink, 0.18);
  return b.figure([
    [0, 0.13, 0, 0.32, 0.16, 0.66, color], [0, 0.16, -0.34, 0.25, 0.16, 0.25, color],
    [0, 0.106, 0.424, 0.132, 0.088, 0.40, color], [0.032, 0.061, 0.68, 0.075, 0.064, 0.19, stripe],
    [0, 0.23, -0.03, 0.055, 0.11, 0.32, stripe],
    [-0.119, 0.193, -0.381, 0.041, 0.047, 0.050, p.ink], [0.119, 0.193, -0.381, 0.041, 0.047, 0.050, p.ink],
    [-0.18, 0.045, 0.08, 0.149, 0.09, 0.34, color], [0.18, 0.045, 0.08, 0.149, 0.09, 0.34, color],
  ]);
}

export function paper(b: Blocks, p: Palette, kind: 'message' | 'task'): Group {
  const plane = new Group();
  if (kind === 'message') {
    plane.add(b.foldedWing(p.porcelain, 1), b.foldedWing(p.porcelain.clone().lerp(p.accent, 0.38), -1));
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
  const rail = p.accent.clone().lerp(p.porcelain, 0.33);
  b.addPipe(from, to, p.accent);
  if (!dy) b.shade(x, y - 0.58, z, dx + 1.7, dz + 1.7, p.shadow);
  // Braces support the transparent conduit and leave the capsule visible along the run.
  for (const side of [-1, 1]) {
    const ox = dx ? 0 : side * 0.34;
    const oy = dy ? 0 : -0.32;
    const oz = dx ? side * 0.34 : dy ? -0.27 : 0;
    b.add(x + ox, y + oy, z + oz, dx + 0.078, dy + 0.078, dz + 0.078, rail, true);
  }
  const rings = Math.max(1, Math.ceil(length / 1.23));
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
  ], true, 'cylinder'));
  shell.add(b.figure([
    [0, 0.218, 0, 0.33, 0.044, 0.41, p.ink],
    [0, 0.247, 0.045, 0.23, 0.021, 0.035, p.accent],
    [0.217, 0, 0, 0.043, 0.31, 0.42, p.ink],
  ], true));
  return shell;
}
