import { Color, InstancedMesh, Matrix4, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { avatar } from './avatar';
import type { OfficeAgent } from './model';
import { Blocks, type officePalette } from './scenery';

const tone = (hex: string) => new Color(hex);
const palette = {
  stone: tone('#404040'), litGlass: tone('#ddeeff'), slab: tone('#202020'), shadow: tone('#000000'), wood: tone('#806040'), porcelain: tone('#eeeeee'), lane: tone('#303040'),
  muted: tone('#777777'), line: tone('#444444'), back: tone('#101010'), ink: tone('#ffffff'), houses: [tone('#123456')],
  suit: [tone('#3366cc')],
  states: { working: tone('#0000ff'), 'needs-you': tone('#ff8800'), idle: tone('#888888'), finished: tone('#00aa00'), unknown: tone('#555555') },
} as unknown as ReturnType<typeof officePalette>;

function makeAgent(state: OfficeAgent['state'] = 'idle'): OfficeAgent {
  return {
    id: 'agent-1',
    name: 'worker',
    kind: 'codex',
    state,
  };
}

describe('avatar motion on campus and project views', () => {
  it('provides limb pose animation when detail is false for an online machine', () => {
    const b = new Blocks();
    const { human, pose, dispose } = avatar(b, palette, makeAgent('idle'), 0, true, false);
    expect(pose).toBeDefined();

    const chassis = human.children.find((child): child is InstancedMesh => child instanceof InstancedMesh);
    expect(chassis).toBeDefined();

    const posAt = (index: number) => {
      const m = new Matrix4();
      chassis!.getMatrixAt(index, m);
      return new Vector3().setFromMatrixPosition(m);
    };
    const count = chassis!.count;
    const before = Array.from({ length: 8 }, (_, i) => posAt(count - 8 + i));
    pose!('stride', 0.25);
    const after = Array.from({ length: 8 }, (_, i) => posAt(count - 8 + i));
    expect(after.some((v, i) => !v.equals(before[i]!))).toBe(true);
    dispose();
  });

  it('omits limb pose animation when the machine is offline', () => {
    const b = new Blocks();
    const { pose, dispose } = avatar(b, palette, makeAgent('idle'), 0, false, false);
    expect(pose).toBeUndefined();
    dispose();
  });
});

it('widens only the working campus mark and restores it on the next state change', () => {
  const b = new Blocks();
  for (const detail of [false, true]) {
    const figure = avatar(b, palette, makeAgent('idle'), 0, true, detail);
    const mark = figure.stateMark;
    const matrix = new Matrix4();
    mark.getMatrixAt(0, matrix);
    const idle = matrix.clone();
    figure.paint('working');
    mark.getMatrixAt(0, matrix);
    if (detail) expect(matrix.equals(idle)).toBe(true);
    else expect(matrix.elements[0]).toBeGreaterThanOrEqual(1);
    expect(mark.count).toBe(1);
    figure.paint('needs-you');
    expect(mark.visible).toBe(false);
    expect(figure.halo.visible).toBe(true);
    figure.paint('idle');
    mark.getMatrixAt(0, matrix);
    expect(mark.visible).toBe(true);
    expect(matrix.equals(idle)).toBe(true);
    figure.dispose();
  }
  b.dispose();
});
