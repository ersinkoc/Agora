import { Color, type Vector3 } from 'three';
import { isColourName, type MachineColour } from '../net/machineColour';

const WARM_WINDOW = new Color('#ffe07a');
const DARK_WINDOW = new Color('#131926');
import {
  PARK_D, PARK_W, PAVILION_BASE, PAVILION_BENCHES, PAVILION_DECK, PAVILION_LANTERNS, PAVILION_POSTS, type GardenPlot,
} from './campusPlan';
import { EAST_TREE, GARDEN_BED, GARDEN_PATH_OFFSET, GARDEN_PLANTS, GARDEN_Y, GARDEN_Z, LIFT_BRIDGE_END, LIFT_TREE, LIFT_X, LIFT_Z, courtFurniture, type GardenCourt, type GardenLayout } from './garden';
import { BASE_FLOOR_Y, FLOOR_DOOR } from './floorPlan';
import { LIFT_CAR_DEPTH, LIFT_GROUND_LANDING_OFFSET, LIFT_LANDING_TOP, LIFT_SIDE_CLEARANCE } from './lift';
import { FLOOR_D, FLOOR_W, LEVEL_H, plants, type Blocks, type Palette, type Slot } from './scenery';

// A large lit surface needs headroom for sun and shade. Keep the chosen hue, with amber
// less saturated on the facade so the roof signal reads separately from the trim.
export function facadeColour(p: Palette, hue: MachineColour): Color {
  if (isColourName(hue)) return p.machine[hue];
  const colour = new Color(hue);
  const light = 0.2126 * colour.r + 0.7152 * colour.g + 0.0722 * colour.b;
  const min = p.daylight ? 0.06 : 0.14;
  const max = p.daylight ? 0.40 : 0.58;
  if (light < min) colour.lerp(new Color(1, 1, 1), (min - light) / (1 - light));
  if (light > max) colour.multiplyScalar(max / light);
  if (colour.r > colour.g && colour.g > colour.b * 1.5 && colour.g > colour.r * 0.18) {
    colour.lerp(new Color().setScalar(Math.max(min, Math.min(max, light))), 0.66);
  }
  return colour;
}

export function houseStyle(p: Palette, identity: string, online: boolean, hue?: MachineColour) {
  let index = 0;
  for (const glyph of identity) index = (index * 31 + glyph.codePointAt(0)!) >>> 0;
  const profile = index % p.houses.length;
  // t-2951: in daylight an offline house is a step darker than the ground it stands on, so it reads as "off", not as missing.
  const facade = online && hue ? facadeColour(p, hue) : p.houses[profile]!;
  return { profile, facade: online ? facade : p.daylight ? p.stone.clone().lerp(p.muted, 0.42) : p.stone };
}

function lantern(b: Blocks, p: Palette, x: number, y: number, z: number, height = 1.65) {
  b.roundProp(x, y + 0.09, z, 0.45, 0.18, 0.45, p.stone);
  b.add(x, y + height / 2, z, 0.09, height, 0.09, p.muted);
  b.add(x + 0.18, y + height, z, 0.45, 0.16, 0.32, p.stone);
  b.lightPool(x + 0.27, y + 0.009, z, 2 * height, 2 * height, p.lamp);
  b.add(x + 0.27, y + height - 0.085, z, 0.24, 0.045, 0.21, p.porcelain, true);
}

function bench(b: Blocks, p: Palette, x: number, y: number, z: number) {
  for (const end of [-0.64, 0.64]) b.add(x + end, y + 0.17, z, 0.15, 0.34, 0.48, p.muted);
  for (let i = 0; i < 3; i++) b.add(x, y + 0.34, z - 0.21 + 0.17 * i, 1.72, 0.085, 0.14, p.wood);
  for (let i = 0; i < 2; i++) b.add(x, y + 0.53 + 0.15 * i, z - 0.24, 1.72, 0.11, 0.08, p.wood);
  b.shade(x + 0.15, y + 0.015, z + 0.12, 3.1, 1.5, p.shadow);
}

export function plaza(b: Blocks, p: Palette, lots: readonly Vector3[], width: number, depth: number, centerZ: number, close: boolean, parks: readonly GardenPlot[]) {
  const trim = p.stone.clone().lerp(p.muted, 0.15);
  if (close) {
    b.add(0, -0.79, centerZ, width - 0.65, 0.36, depth - 0.65, p.line);
    b.add(0, -0.54, centerZ, width, 0.27, depth, trim);
    b.add(0, -0.30, centerZ, width - 0.27, 0.23, depth - 0.27, p.stone);
    const joint = p.stone.clone().lerp(p.line, 0.41);
    const stride = 2.1;
    for (let x = stride / 2; x < width / 2 - 0.18; x += stride) {
      for (const side of [-1, 1]) b.add(side * x, -0.181, centerZ, 0.029, 0.019, depth - 0.49, joint);
    }
    for (let z = stride / 2; z < depth / 2 - 0.18; z += stride) {
      for (const side of [-1, 1]) b.add(0, -0.181, centerZ + side * z, width - 0.49, 0.019, 0.029, joint);
    }
  } else {
    // Two rounded layers in the existing box and cylinder batches. No new material or draw pass.
    const lawn = p.daylight ? p.mint.clone().lerp(p.porcelain, 0.38) : p.stone.clone().lerp(p.foliage, 0.028);
    const path = p.daylight ? p.porcelain.clone().lerp(WARM_WINDOW, 0.55) : p.stone.clone().lerp(p.wood, 0.28);
    for (const [out, y, colour] of [[0.32, -0.61, p.lane], [0, -0.39, lawn]] as const) {
      const r = 3 + out;
      const w = width - 6;
      const d = depth - 6;
      b.add(0, y, centerZ, w, 0.4, d + 2 * r, colour);
      for (const side of [-1, 1]) {
        b.add(side * (w + r) / 2, y, centerZ, r, 0.4, d, colour);
        for (const end of [-1, 1]) b.roundProp(side * w / 2, y - 0.001, centerZ + end * d / 2, 2 * r, 0.4, 2 * r, colour);
      }
    }
    b.shade(0, -0.84, centerZ, width * 1.65, depth * 1.6, p.shadow);
    const paving = p.slab.clone().lerp(p.wood, 0.22);
    const rear = centerZ - depth / 2 + 2.4;
    for (const side of [-1, 1]) {
      const edgeX = side * (width / 2 - 1.3);
      b.add(edgeX, -0.17, centerZ, 1.35, 0.04, depth - 8, path);
      b.add(0, -0.17, centerZ + side * (depth / 2 - 4), width - 1.3, 0.045, 1.35, path);
      for (let j = -2; j <= 2; j++) {
        const z = centerZ + j * (depth - 13) / 5;
        if (parks.some((park) => Math.abs(park.x - edgeX) < PARK_W && Math.abs(park.z - z) < PARK_D)) continue;
        plants(b, p, edgeX + side * 0.78, -0.16, z, 1.35);
        b.lightPool(edgeX, -0.14, z + 1.1, 5.2, 6, p.lamp);
        lantern(b, p, edgeX + side * 0.78, -0.16, z + 1.1);
      }
      b.add(side * width * 0.22, -0.171, rear, width * 0.34, 0.057, 2.15, paving);
      for (const offset of [-0.29, 0, 0.29]) {
        const x = side * width * 0.22 + offset * width * 0.34;
        plants(b, p, x, -0.14, rear - 0.38, 1.25);
      }
      bench(b, p, side * width * 0.22, -0.14, rear + 0.4);
    }
  }
  for (const lot of lots) {
    const { x, z } = lot;
    b.add(x, -0.104, z, 15.08, 0.18, 13.42, p.line);
    b.add(x, -0.004, z, 14.89, 0.025, 13.21, p.stone.clone().lerp(p.lane, 0.62));
    b.shade(x + 0.54, 0.014, z + 0.46, 16.3, 14, p.shadow);
    b.add(x, 0.016, z + 5.84, 11.84, 0.023, 1.42, p.slab);
    // Multi-tone stone pavers along the front promenade (instanced, 0 extra draw calls).
    const paverA = p.stone.clone().lerp(p.lane, 0.48);
    const paverB = p.stone.clone().lerp(p.slab, 0.36);
    for (let i = -5; i <= 5; i++) {
      b.add(x + i * 1.04, 0.028, z + 5.84, 0.94, 0.014, 1.08, Math.abs(i) % 2 === 0 ? paverA : paverB);
    }
    for (const edge of [-0.63, 0.63]) b.add(x, 0.038, z + 5.84 + edge, 11.75, 0.038, 0.12, trim);
    for (let i = -4; i <= 4; i++) b.add(x + i * 0.8, 0.035, z + 6.43, 0.47, 0.022, 0.095, p.porcelain);
    b.roundProp(x + LIFT_TREE.x, -0.07, z + LIFT_TREE.z, 1.52, 0.19, 1.52, trim);
    plants(b, p, x + LIFT_TREE.x, 0.022, z + LIFT_TREE.z, LIFT_TREE.scale);
    plants(b, p, x + EAST_TREE.x, 0.032, z + EAST_TREE.z, EAST_TREE.scale);
    for (const side of [-1, 1]) {
      lantern(b, p, x + side * 6.76, 0.033, z + 2.45);
      if (!close) {
        b.add(x + side * 6.79, 0.06, z - 2.45, 0.92, 0.16, 3.2, p.stone);
        for (let i = 0; i < 3; i++) plants(b, p, x + side * 6.79, 0.16, z - 3.47 + i * 0.96, 0.75);
      }
    }
  }

  for (const park of parks) perimeterPark(b, p, park);
}

function perimeterPark(b: Blocks, p: Palette, { x, z, grove }: GardenPlot) {
  const edge = p.wood.clone().lerp(p.stone, 0.62);
  const grass = p.foliage.clone().lerp(p.stone, 0.48);
  const hedge = p.foliage.clone().lerp(p.panel, 0.25);
  const leaf = p.foliage.clone().lerp(p.porcelain, 0.16);
  b.add(x, -0.123, z, PARK_W, 0.124, PARK_D, p.line);
  b.add(x, -0.042, z, PARK_W - 0.11, 0.08, PARK_D - 0.11, edge);
  b.add(x, 0.01, z, PARK_W - 0.29, 0.049, PARK_D - 0.29, grass);
  for (let i = 0; i < 6; i++) {
    b.add(x, 0.047, z + (i - 2.5) * 0.73, 1.1 + (i % 2) * 0.10, 0.025, 0.64, p.stone);
  }
  for (const side of [-1, 1]) {
    const treeX = x + side * 1.33;
    const treeZ = z - side * 0.88;
    if (grove) {
      // The grove uses irregular, ground-planted trees and understory alongside the path.
      b.shade(treeX + 0.14, 0.04, treeZ + 0.22, 2.1, 2.7, p.shadow);
      b.roundProp(treeX, 0.56, treeZ, 0.15, 1.05, 0.18, p.wood);
      b.crown(treeX, 1.55, treeZ, 1.21, 1.48, 1.21, hedge);
      b.crown(treeX + side * 0.33, 1.89, treeZ - 0.14, 0.84, 0.92, 0.84, leaf);
      b.crown(treeX - side * 0.26, 1.19, treeZ - 0.12, 0.95, 0.84, 0.93, leaf);
    } else {
      plants(b, p, treeX, 0.035, treeZ, 1.25);
    }
    for (let i = 0; i < 5; i++) {
      const along = z + (i - 2) * 0.69;
      b.crown(x + side * (1.90 - (i % 2) * 0.12), 0.25, along, 0.46, 0.48 + (i % 2) * 0.14, 0.72, i % 2 ? leaf : hedge);
    }
  }
  if (!grove) {
    // One courtyard bench faces the walk and leaves the path clear.
    bench(b, p, x - 1.04, 0.038, z - 1.3);
    lantern(b, p, x + 1.38, 0.038, z + 1.63, 1.34);
  }
}

function garden(b: Blocks, p: Palette, x: number, z: number) {
  const grass = p.foliage.clone().lerp(p.slab, 0.68);
  b.add(x, -0.06, z, 6.3, 0.24, 4.65, p.line);
  b.add(x, 0.088, z, 6.05, 0.089, 4.39, grass);
  b.add(x, 0.145, z + 0.85, 5.8, 0.047, 1.04, p.stone);
  for (const side of [-1, 1]) {
    plants(b, p, x + side * 2.01, 0.14, z - 1.08, 1.62);
    lantern(b, p, x + side * 2.62, 0.14, z + 1.35, 1.13);
  }
  bench(b, p, x, 0.17, z + 0.86);
}

function reflectingGarden(b: Blocks, p: Palette, x: number, z: number) {
  const edge = p.porcelain.clone().lerp(p.stone, 0.64);
  const deep = p.water.clone().lerp(p.back, 0.25);
  b.add(x, -0.056, z, 6.3, 0.254, 4.65, p.line);
  b.add(x, 0.105, z, 6.08, 0.09, 4.43, p.stone);
  b.roundProp(x, 0.218, z - 0.26, 4.13, 0.166, 2.75, edge);
  b.roundProp(x, 0.299, z - 0.26, 3.91, 0.021, 2.53, deep);
  b.roundProp(x - 0.13, 0.312, z - 0.24, 3.58, 0.013, 2.25, p.water);
  for (const [dx, dz, w] of [[-0.8, -0.73, 1.56], [0.51, 0.01, 1.40], [-0.4, 0.47, 0.95]] as const) {
    b.roundProp(x + dx, 0.322, z + dz, w, 0.011, 0.029, p.litGlass);
  }
  for (const side of [-1, 1]) {
    plants(b, p, x + side * 2.29, 0.15, z - 1.21, 1.06);
    lantern(b, p, x + side * 2.38, 0.15, z + 1.40, 0.98);
  }
  bench(b, p, x, 0.15, z + 1.59);
}

export function courtyard(b: Blocks, p: Palette, hub: Vector3, post: Vector3) {
  const { x, z } = hub;
  garden(b, p, x - 10.1, z - 0.92);
  reflectingGarden(b, p, x + 10.1, z - 0.92);
  const paving = p.wood.clone().lerp(p.stone, 0.64);
  for (const side of [-1, 1]) {
    const path = x + side * 6.28;
    b.add(path, -0.145, z + 0.87, 3.38, 0.086, 1.19, paving);
    for (let i = 0; i < 4; i++) b.add(path - 1.16 + i * 0.76, -0.097, z + 0.87, 0.039, 0.026, 1.08, p.line);
  }
  const deck = PAVILION_DECK;
  b.add(x, -0.048, z + deck.z, deck.width + 0.34, 0.25, deck.depth + 0.16, p.line);
  b.add(x, 0.095, z + deck.z, deck.width, 0.11, deck.depth, p.stone);
  b.add(x, 0.15, z + 2.69, 7.72, 0.008, 1.03, paving);
  for (let joint = -6; joint <= 6; joint++)
    b.add(x + joint * 0.55, 0.155, z + 2.69, 0.022, 0.006, 1.02, p.stone);
  for (const side of [-1, 1]) {
    plants(b, p, x + side * 3.46, 0.16, z - 1.75, 1.25);
  }
  for (const lamp of PAVILION_LANTERNS) lantern(b, p, x + lamp.x, 0.15, z + lamp.z, 1.20);
  for (const seat of PAVILION_BENCHES) bench(b, p, x + seat.x, 0.15, z + seat.z);
  // The overhang and its slender columns give the sorting pavilion a visible entrance.
  const canopy = p.houses[1]!.clone().lerp(p.wood, 0.31);
  b.add(x, 1.58, z + 1.0, 4.23, 0.15, 1.6, canopy);
  for (let slat = -5; slat <= 5; slat++) {
    b.add(x + slat * 0.345, 1.67, z + 1.20, 0.088, 0.092, 1.14, p.stone);
  }
  for (const column of PAVILION_POSTS) {
    b.roundProp(x + column.x, 0.84, z + column.z, column.width, 1.40, column.depth, p.muted);
    b.add(x + Math.sign(column.x) * 1.28, 1.493, z + 1.51, 0.58, 0.025, 0.043, p.porcelain, true);
  }
  b.shade(x + 0.44, 0.159, z + 0.44, 6.12, 4.63, p.shadow);
  b.roundProp(x, 0.245, z + PAVILION_BASE.z, PAVILION_BASE.width, 0.21, PAVILION_BASE.depth, p.stone);
  b.roundProp(x, 0.95, z - 0.18, 3.16, 1.37, 2.21, p.houses[1]!);
  for (const side of [-1, 1]) {
    b.add(x + side * 1.54, 0.94, z - 0.12, 0.09, 1.1, 1.7, p.back);
    for (let i = 0; i < 3; i++) b.add(x + side * 1.595, 0.65 + 0.24 * i, z - 0.16, 0.036, 0.035, 1.31, p.accent, true);
  }
  b.add(x, 0.951, z + 0.951, 2.52, 1.05, 0.071, p.back);
  for (let bay = -1; bay <= 1; bay++) {
    b.add(x + bay * 0.77, 0.95, z + 1.01, 0.64, 0.26, 0.045, p.accent, true);
    b.add(x + bay * 0.77, 0.59, z + 1.01, 0.59, 0.08, 0.07, p.muted);
  }
  b.roundProp(x, 1.68, z - 0.18, 3.73, 0.28, 2.74, p.machine.teal);
  b.roundProp(x, 1.88, z - 0.18, 2.81, 0.19, 2.07, p.lane);
  b.roundProp(x, 2.045, z - 0.18, 0.88, 0.17, 0.88, p.accent);
  b.roundProp(x, 2.191, z - 0.18, 0.51, 0.22, 0.51, p.porcelain);
  for (const side of [-1, 1]) {
    b.add(x + side * 1.53, 0.88, z + 0.78, 0.17, 1.61, 0.17, p.stone);
    b.add(x + side * 1.41, 1.671, z + 0.78, 0.28, 0.045, 0.45, p.porcelain, true);
    b.add(x + side * 0.31, 2.008, z + 0.57, 0.11, 0.04, 0.54, p.houses[0]!);
  }
  b.add(x, 0.18, (post.z + z) / 2 - 0.15, 1.28, 0.15, z - post.z - 0.14, p.stone);
  b.add(x, 0.365, z - 1.49, 1.07, 0.32, 0.75, p.lane);
}

export function buildingCore(b: Blocks, p: Palette, base: Vector3, levels: number, style: ReturnType<typeof houseStyle>, online: boolean, close: boolean) {
  const { x, z } = base;
  const { facade, profile } = style;
  const top = 0.42 + (levels - 1) * LEVEL_H;
  const rear = z - FLOOR_D / 2 - (levels - 1) * 0.9;
  const liftX = x - FLOOR_W / 2 - 0.41;
  const shell = facade.clone().lerp(p.stone, 0.36);
  // A rear lift spine gives the open floor plates a visible load-bearing structure.
  b.add(liftX, (top + 2.45) / 2, rear + 0.66, 1.19, top + 2.45, 1.59, shell);
  b.add(liftX + 0.61, top / 2 + 1.1, rear + 0.67, 0.075, top + 1.8, 1.12, p.back);
  b.add(liftX + 0.67, top / 2 + 1.1, rear + 0.67, 0.04, top + 1.54, 0.092, online ? p.accent : p.muted, online);
  b.add(liftX, top + 2.48, rear + 0.66, 1.43, 0.22, 1.9, p.muted);
  for (const dx of [4.70, 5.57]) {
    b.add(x + dx, (top + 2.2) / 2, rear + 0.45, 0.29, top + 2.2, 0.32, shell);
    b.add(x + dx, top + 2.21, rear + 0.45, 0.47, 0.112, 0.49, p.stone);
  }
  for (let level = 0; level < levels; level++) {
    const y = 0.42 + level * LEVEL_H;
    const floorRear = z - FLOOR_D / 2 - level * 0.9;
    b.add(liftX, y - 0.21, (floorRear + rear) / 2 + 0.89, 1.18, 0.24, Math.max(1.0, floorRear - rear + 1.15), shell);
    b.add(liftX + 0.42, y + 0.72, rear + 0.67, 0.46, 1.41, 0.86, p.muted);
    b.add(liftX + 0.66, y + 1.51, rear + 0.67, 0.078, 0.08, 0.31, online ? p.accent : p.muted, online);
    b.add(x + 5.14, y - 0.24, (floorRear + rear) / 2 + 0.49, 1.19, 0.28, floorRear - rear + 0.93, shell);
  }
  const windowSlots: { level: number; slot: Slot }[] = [];
  if (!close) {
    // At campus distance the rear screen defines the building silhouette and leaves the desks exposed.
    const fins = p.stone.clone().lerp(facade, 0.62);
    for (let bay = 0; bay < 7; bay++) {
      const tall = top + 1.32 + (profile === 2 ? bay * 0.11 : 0);
      b.add(x - 4.9 + bay * 0.91, tall / 2, rear - 0.38, profile === 1 ? 0.32 : 0.12, tall, 0.34, fins);
    }
    // Window bays between the rear fins: softly lit when the machine is online, dark when offline; repainted in place by time of day.
    for (let level = 0; level < levels; level++) {
      const wy = 0.42 + level * LEVEL_H + 0.95;
      for (let bay = 0; bay < 6; bay++) {
        windowSlots.push({
          level,
          slot: b.addSlot(x - 4.445 + bay * 0.91, wy, rear - 0.25, 0.54, 1.08, 0.07, online ? p.litGlass : p.back, online),
        });
      }
    }
    b.add(x - 1.71, top + 2.48, rear + 0.23, 8.12, 0.32, 1.76, shell);
    b.add(x - 1.71, top + 2.68, rear + 0.23, 8.43, 0.15, 1.98, p.stone);
    // Rooftop parapet rim and skylight strip for sharper silhouette.
    for (const dz of [-0.90, 0.90]) {
      b.add(x - 1.71, top + 2.81, rear + 0.23 + dz, 8.43, 0.12, 0.12, p.muted);
    }
    if (profile !== 0) {
      b.add(x - 1.71, top + 2.79, rear + 0.23, 3.6, 0.08, 0.62, online ? p.litGlass : p.muted, online);
    }
    if (!online) {
      // A closed building: architectural shuttered louvers across the threshold plus the front padlock plaque.
      const front = z + FLOOR_D / 2 + 0.75;
      const face = p.daylight ? p.ink : p.back;
      for (const sx of [-3.2, -1.6, 1.6, 3.2]) {
        b.add(x + sx, 0.72, z + FLOOR_D / 2 + 0.06, 1.15, 1.15, 0.08, p.muted);
      }
      b.add(x, 1.3, front, 2.5, 2.2, 0.2, p.porcelain);
      b.add(x, 0.95, front + 0.13, 1.25, 0.85, 0.08, face);
      for (const side of [-1, 1]) b.add(x + side * 0.4, 1.62, front + 0.13, 0.2, 0.55, 0.08, face);
      b.add(x, 1.95, front + 0.13, 1.0, 0.2, 0.08, face);
      b.add(x, 0.98, front + 0.18, 0.14, 0.3, 0.04, p.porcelain);
    }
    if (profile === 0) {
      // A planted roof terrace steps up behind the cutaway.
      b.add(x - 2.34, top + 2.87, rear + 0.33, 5.10, 0.26, 1.43, p.stone);
      b.add(x - 2.34, top + 3.01, rear + 0.34, 4.94, 0.04, 1.19, p.foliage.clone().lerp(facade, 0.43));
      for (const bx of [-4.29, -3.32, -2.33, -1.32, -0.36]) plants(b, p, x + bx, top + 2.98, rear + 0.32, 0.61);
    } else if (profile === 1) {
      // A compact utility roof uses staggered ventilators.
      for (const xOffset of [-4.62, -3.42, -1.99]) {
        b.add(x + xOffset, top + 2.95, rear + 0.23, 0.91, 0.39, 0.75, p.stone);
        for (let i = 0; i < 3; i++) b.add(x + xOffset, top + 3.16, rear + 0.02 + i * 0.19, 0.69, 0.038, 0.056, p.muted);
      }
    } else {
      // Two aerials give the smallest tower a recognisable roofline.
      for (const bx of [-3.91, -2.42]) {
        b.roundProp(x + bx, top + 2.89, rear + 0.30, 0.63, 0.23, 0.59, facade);
        b.add(x + bx, top + 3.40, rear + 0.30, 0.13, 0.92, 0.13, p.muted);
        b.add(x + bx, top + 3.72, rear + 0.30, 0.89, 0.094, 0.12, p.stone);
        b.add(x + bx, top + 3.86, rear + 0.30, 0.13, 0.091, 0.13, p.porcelain, online);
      }
    }
  }
  return (activeFloors: readonly boolean[], glow: number) => {
    if (!online || !windowSlots.length) return;
    const clamped = Math.max(0, Math.min(1, glow));
    const lit = p.litGlass.clone().lerp(WARM_WINDOW, clamped);
    const dim = p.litGlass.clone().lerp(DARK_WINDOW, clamped * 0.9);
    for (const { level, slot } of windowSlots) {
      b.paint(slot, activeFloors[level] ? lit : dim);
    }
  };
}

export function postalStation(b: Blocks, p: Palette, mail: Vector3, floorZ: number, facade: Color, online: boolean) {
  const x = mail.x;
  const y = mail.y;
  const z = mail.z;
  const deckZ = (floorZ + z) / 2;
  b.add(x - 0.78, y - 0.99, deckZ, 2.12, 0.22, z - floorZ + 0.95, facade);
  b.add(x - 1.5, y - 0.85, deckZ, 0.07, 0.048, z - floorZ + 0.93, p.porcelain);
  b.add(x - 0.31, y - 0.31, z + 0.19, 0.93, 1.01, 0.79, p.stone);
  b.add(x - 0.31, y - 0.05, z + 0.595, 0.61, 0.15, 0.065, p.back);
  b.add(x - 0.31, y - 0.056, z + 0.635, 0.48, 0.042, 0.035, online ? p.accent : p.muted, online);
  b.roundProp(x, y, z, 0.98, 0.21, 0.98, facade);
  b.roundProp(x, y, z, 0.69, 0.225, 0.69, p.back);
}

function compactGarden(b: Blocks, p: Palette, lot: Vector3, facade: Color) {
  const { x, z } = lot;
  const garden = z + GARDEN_Z;
  const tint = p.foliage.clone().lerp(p.stone, 0.56);
  b.add(x + GARDEN_BED.x, 0.137, garden, GARDEN_BED.width, 0.057, GARDEN_BED.depth - 0.05, tint);
  for (const { x: dx, scale } of GARDEN_PLANTS) plants(b, p, x + dx, GARDEN_Y, garden, scale);
  for (const side of [-1, 1]) {
    const path = garden + side * GARDEN_PATH_OFFSET;
    for (let tile = 0; tile < 8; tile++)
      b.add(x - 4.93 + tile * 0.51, 0.122, path, 0.49, 0.012, 0.49, p.wood.clone().lerp(p.stone, tile % 3 ? 0.62 : 0.50));
    b.add(x - 3.14, 0.159, garden + side * 0.365, 2.89, 0.063, 0.038, p.wood);
    for (const dx of [-4.02, -3.78, -2.52, -2.29]) {
      b.crown(x + dx, 0.211, garden + side * 0.247, 0.18, 0.13, 0.142, p.foliage);
      b.crown(x + dx - 0.027, 0.271, garden + side * 0.24, 0.08, 0.069, 0.086, p.houses[1]!.clone().lerp(p.porcelain, 0.28));
    }
  }
  bench(b, p, x - 3.14, GARDEN_Y, garden);
  for (const end of [-5.47, -0.84]) {
    const bx = x + end;
    b.add(bx, GARDEN_Y, garden - 1.43, 0.42, 0.035, 0.10, facade, true);
    b.add(bx, GARDEN_Y, garden + 1.43, 0.42, 0.035, 0.10, facade, true);
  }
}

function landscapedCourt(b: Blocks, p: Palette, lot: Vector3, court: GardenCourt, facade: Color) {
  const { x, z, width, depth } = courtFurniture(court);
  const px = lot.x + x;
  const pz = lot.z + z;
  const edge = facade.clone().lerp(p.stone, 0.48);
  const gravel = p.stone.clone().lerp(p.wood, 0.55);
  const soil = p.wood.clone().lerp(p.line, 0.53);
  b.add(px, 0.195, pz, width, 0.14, depth, edge);
  b.add(px, 0.27, pz, width - 0.10, 0.025, depth - 0.095, soil);
  if (court.centerpiece === 'fountain') {
    b.roundProp(px, 0.297, pz, width - 0.16, 0.19, depth - 0.08, p.stone);
    b.roundProp(px, 0.394, pz, width - 0.27, 0.022, depth - 0.18, p.water);
    b.roundProp(px, 0.475, pz, 0.19, 0.168, 0.19, p.stone);
    b.roundProp(px, 0.566, pz, 0.31, 0.047, 0.31, p.porcelain);
    b.roundProp(px, 0.619, pz, 0.033, 0.077, 0.033, p.litGlass);
  } else if (court.centerpiece === 'orchard') {
    for (const local of [-0.48, 0.48]) plants(b, p, px + local, 0.285, pz, 0.61);
  } else {
    for (let flower = 0; flower < 9; flower++) {
      const fx = px - 0.64 + flower * 0.16;
      const fz = pz + (flower % 2 ? 0.13 : -0.11);
      b.crown(fx, 0.34, fz, 0.20, 0.16, 0.20, p.foliage);
      b.crown(fx, 0.43 + (flower % 3) * 0.035, fz, 0.14, 0.09, 0.13, p.houses[flower % 3]!.clone().lerp(p.porcelain, 0.34));
    }
  }
  for (const side of [-1, 1]) {
    const path = pz + side * court.halfDepth;
    const steps = Math.floor(court.halfWidth * 4);
    for (let tile = 0; tile < steps; tile++) {
      b.add(px + (tile - (steps - 1) / 2) * 0.44, 0.122, path, 0.416, 0.014, 0.47,
        tile % 3 === 0 ? gravel : p.stone);
    }
    const direction = -side;
    for (const sign of [-1, 1]) {
      const arrow = px + sign * (court.halfWidth - 0.62);
      const paint = facade.clone().lerp(p.porcelain, p.daylight ? 0.35 : 0.59);
      b.add(arrow - direction * 0.05, 0.134, path, 0.25, 0.009, 0.028, paint);
      for (const edge of [-1, 1]) {
        b.add(arrow + direction * 0.076, 0.134, path + edge * 0.042, 0.08, 0.009, 0.028, paint);
        b.add(arrow + direction * 0.043, 0.134, path + edge * 0.067, 0.06, 0.009, 0.023, paint);
      }
    }
    for (const sign of [-1, 1]) {
      b.add(px + sign * (court.halfWidth - 0.31), 0.129, path + side * 0.23, 0.24, 0.014, 0.043, facade, true);
    }
  }
}

function gardenDeck(b: Blocks, p: Palette, lot: Vector3, { deck }: GardenLayout) {
  const shaftSide = LIFT_X + LIFT_SIDE_CLEARANCE;
  const shaftFront = LIFT_Z + LIFT_GROUND_LANDING_OFFSET;
  const layer = (y: number, height: number, trim: number, color: Color) => {
    const left = deck.x - deck.width / 2 - trim;
    const right = deck.x + deck.width / 2 + trim;
    const rear = deck.z - deck.depth / 2 - trim;
    const front = deck.z + deck.depth / 2 + trim;
    const slab = (x1: number, x2: number, z1: number, z2: number) =>
      b.add(lot.x + (x1 + x2) / 2, y, lot.z + (z1 + z2) / 2, x2 - x1, height, z2 - z1, color);
    if (left < shaftSide && rear < shaftFront) {
      slab(shaftSide, right, rear, front);
      slab(left, shaftSide, shaftFront, front);
    } else {
      slab(left, right, rear, front);
    }
  };
  layer(-0.035, 0.25, 0.09, p.line);
  layer(0.098, 0.043, 0, p.stone);
}

export function officeGarden(b: Blocks, p: Palette, lot: Vector3, facade: Color, levels: number, layout: GardenLayout, online: boolean) {
  const { x, z } = lot;
  const { courts } = layout;
  gardenDeck(b, p, lot, layout);
  if (courts.length) {
    b.add(x - 0.45, 0.125, z + 6.13, 10.77, 0.012, 0.47, p.wood.clone().lerp(p.stone, 0.61));
    for (const court of courts) landscapedCourt(b, p, lot, court, facade);
  } else {
    compactGarden(b, p, lot, facade);
  }
  const height = 2.12 + BASE_FLOOR_Y + (levels - 1) * LEVEL_H;
  const lift = x + LIFT_X;
  const entranceZ = z + LIFT_Z;
  for (const dx of [-0.58, 0.58]) {
    b.add(lift + dx, height / 2, entranceZ, 0.14, height, 0.14, facade);
    b.add(lift + dx, height / 2, entranceZ + 0.052, 0.045, height - 0.3, 0.046, p.porcelain, true);
  }
  b.add(lift, height, entranceZ, 1.21, 0.15, 1.10, facade);
  b.add(lift, GARDEN_Y - 0.155, entranceZ, 1.26, 0.12, 1.17, p.stone);
  const gardenLanding = entranceZ + LIFT_GROUND_LANDING_OFFSET;
  const pathEnd = z + 7.30;
  b.add(x - 6.31, GARDEN_Y - 0.048, (gardenLanding + pathEnd) / 2, 1.80, 0.09, pathEnd - gardenLanding, p.stone);
  const inactive = p.lane.clone().lerp(p.muted, 0.34);
  const indicator: { height: number; slot: Slot }[] = [];
  const landingLight = (top: number) => {
    b.add(lift - 0.64, top + 0.25, entranceZ + 0.095, 0.19, 0.25, 0.13, p.lane);
    indicator.push({
      height: top,
      slot: b.addSlot(lift - 0.64, top + 0.28, entranceZ + 0.165, 0.092, 0.091, 0.022, inactive, online),
    });
  };
  landingLight(GARDEN_Y);
  for (let level = 0; level < levels; level++) {
    const y = BASE_FLOOR_Y + level * LEVEL_H;
    const floorEntrance = z + FLOOR_DOOR.z - level * 0.9;
    const end = z + LIFT_BRIDGE_END;
    const top = y + LIFT_LANDING_TOP;
    b.add(lift - 0.24, top - 0.14, floorEntrance, 1.58, 0.28, 0.84, facade);
    b.add(lift, top - 0.105, (floorEntrance + end) / 2, 1.21, 0.21, end - floorEntrance, p.stone);
    b.add(lift, top - 0.012, end - 0.071, 1.15, 0.025, 0.072, p.porcelain);
    landingLight(top);
  }

  const deckPlate = p.stone.clone().lerp(facade, 0.38);
  const guide = online ? p.accent.clone().lerp(p.porcelain, 0.38) : p.muted;
  const car = b.figure([
    [0, -0.046, 0, 0.99, 0.084, LIFT_CAR_DEPTH, p.lane],
    [0, -0.008, 0, 0.97, 0.016, 0.964, deckPlate],
    [-0.39, -0.005, 0, 0.045, 0.010, 0.91, p.porcelain],
    [0.39, -0.005, 0, 0.045, 0.010, 0.91, p.porcelain],
    [0, -0.005, -0.444, 0.84, 0.010, 0.041, guide],
    [0, -0.005, 0.444, 0.84, 0.010, 0.041, guide],
    [0, -0.053, 0.49, 0.66, 0.043, 0.025, guide],
    [-0.46, -0.075, 0, 0.092, 0.033, 0.52, facade],
    [0.46, -0.075, 0, 0.092, 0.033, 0.52, facade],
  ]);
  car.position.set(lift, GARDEN_Y, entranceZ);
  let lit: Slot | undefined;
  let lastHeight: number | undefined;
  return {
    car,
    draw(top: number) {
      if (top === lastHeight) return;
      lastHeight = top;
      car.position.y = top;
      if (!online) return;
      let dock: Slot | undefined;
      for (const stop of indicator) {
        if (Math.abs(top - stop.height) < 0.008) {
          dock = stop.slot;
          break;
        }
      }
      if (lit === dock) return;
      if (lit) b.paint(lit, inactive);
      if (dock) b.paint(dock, guide);
      lit = dock;
    },
  };
}

/** Separate deck outside the machine lots. Its dock connects to the central postal track. */
export function repositoryBuilding(b: Blocks, p: Palette, x: number, z: number) {
  const glass = p.daylight ? p.machine.sky : p.litGlass.clone().lerp(p.panel, 0.23);
  const canopy = p.daylight ? p.machine.violet : p.houses[1]!.clone().lerp(p.back, 0.35);
  b.add(x, 0.015, z, 8.82, 0.17, 5.85, p.line);
  b.add(x, 0.125, z, 8.52, 0.075, 5.56, p.stone);
  b.shade(x + 0.46, 0.171, z + 0.3, 10.1, 6.7, p.shadow);
  b.add(x, 0.35, z, 6.54, 0.38, 4.1, p.stone);
  b.add(x, 1.99, z, 5.92, 3.32, 3.32, p.daylight ? p.ink : p.back);
  b.add(x, 3.73, z - 0.11, 6.18, 0.25, 3.76, canopy);
  b.add(x, 3.93, z - 0.29, 4.2, 0.17, 2.45, p.stone);
  b.roundProp(x, 4.1, z - 0.43, 2.1, 0.18, 1.55, canopy);
  b.roundProp(x, 4.26, z - 0.43, 1.45, 0.14, 1.08, p.accent);
  b.roundProp(x, 4.39, z - 0.43, 0.38, 0.22, 0.32, p.porcelain);
  for (const level of [0.96, 1.92, 2.86]) {
    b.add(x, level + 0.33, z + 1.695, 5.47, 0.09, 0.1, p.stone);
    for (const bay of [-1, 0, 1]) {
      const center = x + bay * 1.72;
      b.add(center, level, z + 1.674, 1.47, 0.62, 0.07, glass);
      b.add(center, level - 0.13, z + 1.721, 1.36, 0.23, 0.024, canopy.clone().lerp(glass, 0.51));
      b.add(center + 0.33, level + 0.06, z + 1.721, 0.13, 0.38, 0.027, p.litGlass);
      b.add(center - 0.30, level + 0.21, z + 1.722, 0.60, 0.044, 0.025, p.porcelain, true);
    }
    for (const side of [-1, 1]) b.add(x + side * 2.99, level, z, 0.07, 0.51, 2.74, glass, true);
  }
  b.add(x, 1.12, z - 1.96, 3.13, 1.41, 0.72, p.stone);
  b.add(x, 1.22, z - 2.35, 2.72, 1.07, 0.065, p.panel);
  for (const side of [-1, 1]) {
    b.add(x + side * 1.11, 1.14, z - 2.4, 0.11, 0.78, 0.08, p.accent, true);
    plants(b, p, x + side * 3.7, 0.17, z + 1.64, 1.7);
    lantern(b, p, x + side * 3.63, 0.17, z - 1.41, 1.28);
  }
  b.add(x, 0.29, z - 2.48, 3.43, 0.28, 1.05, p.lane);
  b.add(x, 0.243, z + 2.46, 2.3, 0.093, 1.11, p.lane);
  b.add(x, 0.289, z + 2.86, 2.1, 0.07, 0.24, p.stone);
  b.add(x, 0.367, z + 2.60, 1.97, 0.087, 0.37, p.stone);
  b.add(x, 0.466, z + 2.29, 1.86, 0.115, 0.44, p.stone);
}
