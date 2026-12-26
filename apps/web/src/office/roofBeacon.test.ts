import { Color, Group, InstancedMesh, Matrix4, Vector3 } from 'three';
import { expect, it, vi } from 'vitest';
import { FloorPulse, FLOOR_PULSE_MS } from './floorPulse';
import { roofBeacon } from './roofBeacon';
import { Blocks, type Palette } from './scenery';

it('keeps the beacon in one batch, shares the floor timer and goes steady when motion stops', () => {
  vi.useFakeTimers();
  const b = new Blocks();
  const pulse = new FloorPulse(vi.fn());
  try {
    const palette = { lamp: new Color('#ffe07a'), states: { 'needs-you': new Color('#ffa020') } } as Palette;
    const update = roofBeacon(b, palette, new Vector3(), 2, pulse, false);
    const group = new Group();
    b.flush(group);
    const lamp = group.children[0] as InstancedMesh;
    const visible = () => {
      const matrix = new Matrix4();
      lamp.getMatrixAt(0, matrix);
      return matrix.determinant() !== 0;
    };
    const colour = () => {
      const c = new Color();
      lamp.getColorAt(0, c);
      return c.getHex();
    };
    expect(visible()).toBe(false);
    update(true);
    expect(visible()).toBe(true);
    const steady = colour();
    expect(vi.getTimerCount()).toBe(0);
    pulse.setEnabled(true);
    update(true);
    expect(vi.getTimerCount()).toBe(1);
    vi.advanceTimersByTime(FLOOR_PULSE_MS);
    expect(colour()).not.toBe(steady);
    pulse.setEnabled(false);
    expect(colour()).toBe(steady);
    expect(vi.getTimerCount()).toBe(0);
    pulse.setEnabled(true);
    update(false);
    expect(visible()).toBe(false);
    expect(vi.getTimerCount()).toBe(0);
    expect(group.children).toEqual([lamp]);
  } finally {
    pulse.clear();
    b.dispose();
    vi.useRealTimers();
  }
});
