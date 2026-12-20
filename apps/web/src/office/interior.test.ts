import { Color, Group, InstancedMesh, Matrix4 } from 'three';
import { expect, it } from 'vitest';
import { Blocks, roomInterior, type Palette } from './scenery';

it('keeps both layers of the walk skyline outside the office and out of its shadow pass', () => {
  const blocks = new Blocks();
  const room = new Group();
  const palette = new Proxy({ daylight: false }, {
    get: (target, key) => key === 'daylight' ? target.daylight : new Color(),
  }) as Palette;
  roomInterior(blocks, palette);
  blocks.flush(room);
  const layers = new Set<number>();
  const matrix = new Matrix4();
  for (const mesh of room.children) {
    if (!(mesh instanceof InstancedMesh)) continue;
    for (let i = 0; i < mesh.count; i++) {
      mesh.getMatrixAt(i, matrix);
      const e = matrix.elements;
      const distance = Math.max(Math.abs(e[12]!), Math.abs(e[14]!));
      if (distance < 10) continue;
      expect(mesh.castShadow).toBe(false);
      if (e[5]! > 5) layers.add(distance);
    }
  }
  expect(Math.max(...layers) - Math.min(...layers)).toBeGreaterThan(5);
  // Walls, metal, distant facades and lights stay instanced across all three sides.
  expect(room.children.length).toBeLessThanOrEqual(4);
  blocks.dispose();
});
