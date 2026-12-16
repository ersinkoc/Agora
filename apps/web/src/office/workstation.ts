import type { Color, Vector3 } from 'three';
import type { OfficeAgent } from './model';
import type { Blocks, Palette, Slot } from './scenery';

type Profile = 'terminal' | 'chat' | 'shell';
const screens = {
  terminal: { width: 0.96, height: 0.49, y: 1.18 },
  chat: { width: 0.62, height: 0.67, y: 1.25 },
  shell: { width: 0.75, height: 0.46, y: 1.16 },
} satisfies Record<Profile, { width: number; height: number; y: number }>;

/** t-6313 step 11: a pixel tick, in steps of `TICK_STEP`: down from the left, then up to the right. */
const TICK = [[-2, 0], [-1, -1], [0, -2], [1, -1], [2, 0], [3, 1]] as const;
const TICK_STEP = 0.026;
/** Where each screen shows its tick (from the screen's centre), on its right, clear of the state marks. The back of the monitor, which
 *  the Office's usual views face, shows it too, mirrored so that it reads as a tick from behind, above the mounting plate. */
const tickAt = { terminal: [0.235, -0.02], chat: [0.13, -0.02], shell: [0.17, -0.09] } satisfies Record<Profile, readonly [number, number]>;

/** Workstation props and schematic display graphics. Real agent output stays in the agent pane. `marks` take the agent's state colour;
 *  `tick` (close up only) shows when it finished. */
export function workstation(b: Blocks, p: Palette, at: Vector3, agent: OfficeAgent, status: Color, online: boolean, detail: boolean): { marks: Slot[]; tick: Slot[] } {
  const { x, y, z } = at;
  const profile: Profile = !detail ? 'terminal' : agent.terminal === false ? 'chat' : agent.kind === 'shell' ? 'shell' : 'terminal';
  const display = screens[profile];
  const dark = p.daylight ? p.ink : p.back;
  const glass = online ? dark.clone().lerp(p.slab, 0.14) : dark;
  const bezel = p.muted.clone().lerp(dark, 0.62);
  const trim = p.muted.clone().lerp(p.stone, 0.25);
  const interfaceTone = glass.clone().lerp(p.litGlass, 0.31);
  const textMark = glass.clone().lerp(p.litGlass, 0.68);
  const center = -0.12;
  const prop = (dx: number, dy: number, dz: number, w: number, h: number, d: number, color: Color, glow = false) =>
    b.add(x + dx, y + dy, z + dz, w, h, d, color, glow);
  const panel = (dx: number, dy: number, w: number, h: number) =>
    prop(center + dx, display.y + dy, -0.955, w, h, 0.010, interfaceTone, online);
  const mark = (dx: number, dy: number, w: number, h: number) =>
    prop(center + dx, display.y + dy, -0.948, w, h, 0.009, textMark, online);
  const liveMark = (dx: number, dy: number, w: number, h: number) =>
    b.addSlot(x + center + dx, y + display.y + dy, z - 0.941, w, h, 0.010, status, online);

  prop(center, 0.808, -0.99, 0.38, 0.052, 0.24, bezel);
  prop(center, 0.949, -1.04, 0.082, 0.23, 0.085, trim);
  prop(center, display.y, -1.051, display.width, display.height, 0.13, bezel);
  prop(center, display.y, -0.978, display.width - 0.055, display.height - 0.064, 0.027, glass, online);
  if (!online) return { marks: [], tick: [] };
  // Just in front of the glass, behind its markings, and just above the desktop.
  b.lightPool(x + center, y + display.y, z - 0.962, display.width * 1.5, display.height * 1.5, p.litGlass, true);
  b.lightPool(x + center, y + 0.785, z - 0.72, 1.44, 0.90, p.litGlass);
  if (!detail) {
    mark(-0.15, 0.062, 0.31, 0.016);
    mark(-0.07, -0.094, 0.36, 0.016);
    return { marks: [liveMark(-0.18, 0.138, 0.35, 0.021), liveMark(-0.07, -0.018, 0.40, 0.021)], tick: [] };
  }
  // The mounting plate is visible when the camera approaches an agent from the side.
  prop(center, display.y - 0.04, -1.124, display.width * 0.48, display.height * 0.37, 0.027, trim);
  prop(center, display.y - 0.036, -1.142, display.width * 0.27, 0.027, 0.016, bezel);

  let stateMarks: Slot[];
  if (profile === 'chat') {
    panel(0, 0.226, 0.50, 0.066);
    mark(-0.15, 0.226, 0.112, 0.013);
    panel(0.082, 0.122, 0.31, 0.082);
    panel(-0.053, 0.003, 0.37, 0.095);
    panel(-0.085, -0.108, 0.30, 0.073);
    mark(0.063, 0.121, 0.19, 0.012);
    mark(-0.093, 0.017, 0.21, 0.012);
    mark(-0.14, -0.089, 0.11, 0.012);
    panel(0, -0.232, 0.49, 0.057);
    stateMarks = [liveMark(0.20, 0.225, 0.034, 0.026), liveMark(0.196, -0.23, 0.049, 0.021)];
  } else if (profile === 'shell') {
    panel(0, 0.148, 0.635, 0.052);
    for (let i = 0; i < 3; i++) {
      mark(-0.235, 0.064 - i * 0.068, 0.095, 0.009);
      mark(-0.068 + i * 0.022, 0.064 - i * 0.068, 0.156 + i * 0.042, 0.012);
    }
    stateMarks = [liveMark(0.272, 0.146, 0.041, 0.022), liveMark(-0.272, -0.135, 0.032, 0.022)];
  } else {
    panel(0, 0.17, 0.845, 0.050);
    panel(0.248, -0.022, 0.278, 0.267);
    mark(0.242, 0.078, 0.148, 0.013);
    mark(0.217, 0.033, 0.098, 0.013);
    for (let i = 0; i < 3; i++) {
      mark(-0.369, 0.087 - i * 0.066, 0.035, 0.014);
      mark(-0.222 + i * 0.035, 0.087 - i * 0.066, 0.173 + i * 0.031, 0.015);
    }
    panel(-0.14, -0.142, 0.40, 0.017);
    stateMarks = [liveMark(0.378, 0.17, 0.043, 0.018), liveMark(-0.372, -0.14, 0.044, 0.024)];
  }

  switch (profile) {
    case 'chat':
      prop(-0.65, 0.823, -0.96, 0.25, 0.060, 0.22, bezel);
      prop(-0.65, 0.874, -0.96, 0.15, 0.042, 0.12, trim);
      prop(-0.65, 0.86, -0.83, 0.10, 0.025, 0.025, p.litGlass, online);
      lamp(0.51);
      break;
    case 'shell':
      prop(0.57, 0.874, -0.97, 0.37, 0.16, 0.31, bezel);
      prop(0.57, 0.965, -0.97, 0.38, 0.038, 0.31, trim);
      prop(0.47, 0.888, -0.807, 0.082, 0.031, 0.018, p.litGlass);
      for (let i = 0; i < 3; i++) prop(0.63, 0.854 + i * 0.028, -0.807, 0.116, 0.008, 0.018, trim);
      break;
    case 'terminal':
      prop(-0.68, 0.839, -0.93, 0.24, 0.111, 0.29, interfaceTone);
      prop(-0.68, 0.907, -0.93, 0.218, 0.026, 0.266, p.porcelain);
      prop(-0.68, 0.924, -0.895, 0.136, 0.015, 0.105, trim);
      lamp(0.52);
      break;
  }
  const [tickX, tickY] = tickAt[profile];
  const pixel = (dx: number, dy: number, dz: number) => b.addSlot(x + center + dx, y + display.y + dy, z + dz, 0.031, 0.031, 0.010,
    p.states.finished, true);
  const tick = [
    ...TICK.map(([dx, dy]) => pixel(tickX + dx * TICK_STEP, tickY + dy * TICK_STEP, -0.934)),
    ...TICK.map(([dx, dy]) => pixel(-dx * TICK_STEP, display.height * 0.32 + dy * TICK_STEP, -1.161)),
  ];
  return { marks: stateMarks, tick };

  function lamp(dx: number) {
    b.lightPool(x + dx, y + 0.785, z - 0.72, 0.68, 0.89, p.lamp);
    prop(dx, 0.80, -0.97, 0.22, 0.034, 0.23, bezel);
    prop(dx, 0.977, -0.97, 0.036, 0.33, 0.04, trim);
    prop(dx, 1.15, -0.86, 0.23, 0.057, 0.27, bezel);
    prop(dx, 1.116, -0.836, 0.168, 0.015, 0.178, p.porcelain, online);
  }
}
