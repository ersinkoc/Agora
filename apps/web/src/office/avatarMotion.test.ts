import { BoxGeometry, Color, InstancedMesh, Matrix4, MeshStandardMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { DESK_STANDING_Z, DESK_TOP } from './floorPlan';
import { avatarMotion, WORK_LEAN } from './avatarMotion';

const color = new Color();
const limbs = [-1, 1].flatMap((side) => [
  [side * 0.31, 0.59, -0.029, 0.13, 0.25, 0.16, color],
  [side * 0.31, 0.459, -0.07, 0.103, 0.10, 0.13, color],
  [side * 0.132, 0.32, 0.018, 0.16, 0.26, 0.17, color],
  [side * 0.132, 0.16, -0.055, 0.195, 0.12, 0.28, color],
] as const);

function sample() {
  const mesh = new InstancedMesh(new BoxGeometry(), new MeshStandardMaterial(), limbs.length + 1);
  mesh.setMatrixAt(0, new Matrix4().makeScale(0.5, 0.47, 0.33).setPosition(0, 0.66, 0));
  limbs.forEach(([x, y, z, w, h, d], index) =>
    mesh.setMatrixAt(index + 1, new Matrix4().makeScale(w, h, d).setPosition(x, y, z)));
  const pose = avatarMotion(mesh, 1, limbs, 0.31, 13);
  const position = (index: number) => {
    const matrix = new Matrix4();
    mesh.getMatrixAt(index, matrix);
    return new Vector3().setFromMatrixPosition(matrix);
  };
  return { mesh, pose, position };
}

describe('Office figure motion', () => {
  it('swings opposite feet and arms without moving the chassis', () => {
    const { mesh, pose, position } = sample();
    const torso = position(0);
    const leftFoot = position(4);
    const rightFoot = position(8);
    pose('stride', 0.25);
    expect(position(0)).toEqual(torso);
    expect(position(4).z).toBeGreaterThan(leftFoot.z);
    expect(position(8).z).toBeLessThan(rightFoot.z);
    expect(position(8).y).toBeGreaterThan(position(4).y);
    expect(position(2).z).toBeLessThan(-0.15);
    expect(position(6).z).toBeGreaterThan(0);
    pose('stride', 0.75);
    expect(position(4).z).toBeLessThan(leftFoot.z);
    expect(position(8).z).toBeGreaterThan(rightFoot.z);
    expect(mesh.instanceMatrix.updateRanges).toEqual([{ start: 16, count: 8 * 16 }]);
    pose('rest', 0);
    expect(position(4)).toEqual(leftFoot);
    expect(position(8)).toEqual(rightFoot);
  });

  it('reports the lower boot even when an unchanged pose skips the upload', () => {
    const { mesh, pose } = sample();
    expect(pose('rest', 0)).toBeCloseTo(0.10);
    const sole = pose('stride', 0.25);
    expect(sole).toBeLessThan(0.10);
    expect(sole).toBeGreaterThan(0);
    const version = mesh.instanceMatrix.version;
    expect(pose('stride', 0.25)).toBe(sole);
    expect(mesh.instanceMatrix.version).toBe(version);
  });

  it('raises one hand at the board and keeps the feet at rest', () => {
    const { pose, position } = sample();
    const leftHand = position(2);
    const rightHand = position(6);
    const feet = [position(4), position(8)];
    pose('board', 0);
    expect(position(2)).toEqual(leftHand);
    expect(position(6).y).toBeGreaterThan(rightHand.y);
    expect([position(4), position(8)]).toEqual(feet);
  });

  it('keeps the working hands clear of the standing desk', () => {
    const { mesh, pose } = sample();
    const world = new Matrix4().makeRotationX(WORK_LEAN).setPosition(0, 0, DESK_STANDING_Z);
    const hand = new Matrix4();
    const point = new Vector3();
    const front = DESK_TOP.z + DESK_TOP.depth / 2;
    for (let step = 0; step < 32; step++) {
      pose('work', (step / 32) * Math.PI * 2 / 13);
      for (const index of [2, 6]) {
        mesh.getMatrixAt(index, hand);
        hand.premultiply(world);
        for (const x of [-0.5, 0.5]) for (const y of [-0.5, 0.5]) for (const z of [-0.5, 0.5]) {
          point.set(x, y, z).applyMatrix4(hand);
          expect(point.z >= front || point.y >= 0.782).toBe(true);
        }
      }
    }
  });

  it('holds a working posture with no repeated uploads when motion is paused', () => {
    const { mesh, pose, position } = sample();
    const hand = position(2);
    pose('work', 0);
    expect(position(2).y).toBeGreaterThan(hand.y);
    expect(position(2).z).toBeLessThan(-0.36);
    const version = mesh.instanceMatrix.version;
    pose('work', 0);
    expect(mesh.instanceMatrix.version).toBe(version);
    pose('work', 0.1);
    expect(mesh.instanceMatrix.version).toBe(version + 1);
  });

  it('stretches both arms up and out on finishing, and lowers them again (t-6313 step 11)', () => {
    const { pose, position } = sample();
    pose('rest', 0);
    const hands = [position(2), position(6)];
    pose('stretch', 0.5);
    // A V at head height, wider than the shoulders.
    for (const index of [2, 6]) expect(position(index).y).toBeGreaterThan(1.05);
    expect(position(2).x).toBeLessThan(-0.4);
    expect(position(6).x).toBeGreaterThan(0.4);
    pose('stretch', 0.9999);
    expect(position(2).distanceTo(hands[0]!)).toBeLessThan(0.01);
    expect(position(6).distanceTo(hands[1]!)).toBeLessThan(0.01);
  });
});
