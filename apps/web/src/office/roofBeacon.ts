import type { Vector3 } from 'three';
import type { FloorPulse } from './floorPulse';
import { BASE_FLOOR_Y } from './floorPlan';
import { LEVEL_H, type Blocks, type FloorPaint, type Palette } from './scenery';

/** One lamp per online house. The floor timer already handles pause, visibility and reduced motion. */
export function roofBeacon(b: Blocks, p: Palette, base: Vector3, levels: number, pulse: FloorPulse, waiting: boolean) {
  const x = base.x + 5.96;
  const y = BASE_FLOOR_Y + (levels - 1) * LEVEL_H + 3.14;
  const z = base.z - (levels - 1) * 0.9 - 4.82;
  const bright = p.states['needs-you'].clone().lerp(p.lamp, 0.5);
  const low = bright.clone().multiplyScalar(0.65);
  // A light above a square dot, flanked by two rays. The shape stays readable on an amber machine.
  const parts = [
    b.addSlot(x, y - 0.33, z, 0.98, 0.84, 0.98, bright, true),
    b.addSlot(x, y + 1.43, z, 0.95, 2.06, 0.95, bright, true),
    ...[-1, 1].map((side) => b.addSlot(x + side * 1.68, y + 0.87, z, 0.92, 0.30, 0.30, bright, true)),
  ];
  const paint: FloorPaint = (_, dimmed) => {
    for (const part of parts) b.paint(part, dimmed ? low : bright);
  };
  let shown: boolean | undefined;
  const update = (show: boolean) => {
    if (show === shown) return;
    shown = show;
    for (const part of parts) b.show(part, show);
    const dimmed = pulse.track(paint, show);
    if (show) paint('needs-you', dimmed);
  };
  update(waiting);
  return update;
}
