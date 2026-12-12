import { DynamicDrawUsage, Euler, Matrix4, Quaternion, Vector3, type InstancedMesh } from 'three';
import type { Blocks } from './scenery';

type Part = Parameters<Blocks['figure']>[0][number];
/** `stretch` (t-6313 step 11): an agent that just finished stands and stretches, its phase running from 0 to 1. */
export type AvatarPose = 'rest' | 'stride' | 'work' | 'board' | 'stretch';
export const WORK_LEAN = -0.05;
const CYCLE = Math.PI * 2;
const SHOULDER_Y = 0.78;
const HIP_Y = 0.49;

/** Limbs sit at the end of the body's instance buffer, in two arm/leg groups. */
export function avatarMotion(body: InstancedMesh, first: number, limbs: readonly Part[], shoulder: number, cadence: number) {
  const matrix = new Matrix4();
  const rotation = new Quaternion();
  const angles = new Euler(0, 0, 0, 'YXZ');
  const offset = new Vector3();
  const scale = new Vector3();
  const range = { start: first * 16, count: limbs.length * 16 };
  let lastPose: AvatarPose = 'rest';
  let lastPhase = 0;
  const restSole = limbs[3]![1] - limbs[3]![4] / 2;
  let sole = restSole;
  body.instanceMatrix.setUsage(DynamicDrawUsage);
  body.computeBoundingSphere();
  // InstancedMesh caches its sphere. Allow the hands and feet to reach outside the neutral pose.
  if (body.boundingSphere) body.boundingSphere.radius += 0.26;

  const transformLimb = (start: number, pivotX: number, pivotY: number, pitch: number, yaw: number, extension: number, lift = 0, roll = 0) => {
    rotation.setFromEuler(angles.set(pitch, yaw, roll));
    for (let i = start; i < start + 2; i++) {
      const [x, y, z, w, h, d] = limbs[i]!;
      offset.set(x - pivotX, (y - pivotY) * extension, z).applyQuaternion(rotation);
      offset.x += pivotX;
      offset.y += pivotY + lift;
      body.setMatrixAt(first + i, matrix.compose(offset, rotation, scale.set(w, h * extension, d)));
    }
  };

  return (pose: AvatarPose, phase: number) => {
    if (pose === lastPose && phase === lastPhase) return sole;
    lastPose = pose;
    lastPhase = phase;
    const stride = pose === 'stride' ? Math.sin(phase * CYCLE) : 0;
    sole = pose === 'stride' ? Infinity : restSole;

    for (let i = 0; i < 2; i++) {
      const side = i === 0 ? -1 : 1;
      const arm = i * 4;
      let pitch = -side * stride * 0.33;
      let yaw = 0;
      let extension = 1;
      let roll = 0;
      if (pose === 'work') {
        const tap = phase ? Math.sin(phase * cadence + i * Math.PI) : 0;
        pitch = 1.53 + tap * 0.14;
        yaw = side * (i === 0 ? 0.17 : 0.43);
        extension = 1.22;
      } else if (pose === 'stretch') {
        // Both arms up and out to the sides, a V at head height, and down again.
        const raise = Math.sin(Math.PI * Math.min(1, Math.max(0, phase)));
        pitch = 2.8 * raise;
        roll = side * 0.5 * raise;
        extension = 1 + 0.3 * raise;
      } else if (pose === 'board' && i === 1) {
        pitch = 1.72 + (phase ? Math.sin(phase * cadence * 0.42) * 0.08 : 0);
        yaw = 0.20;
      }
      transformLimb(arm, side * shoulder, SHOULDER_Y, pitch, yaw, extension, 0, roll);
      const step = side * stride;
      transformLimb(arm + 2, side * 0.132, HIP_Y, step * 0.54, 0, 1, step * 0.042);
      if (pose === 'stride') {
        // The final matrix for this leg is its boot. Use the lowest Y of its transformed box.
        const m = matrix.elements;
        const bottom = offset.y - (Math.abs(m[1]!) + Math.abs(m[5]!) + Math.abs(m[9]!)) / 2;
        sole = Math.min(sole, bottom);
      }
    }
    // A hidden mesh can go several frames without uploading. Keep only the newest complete limb range.
    body.instanceMatrix.updateRanges[0] = range;
    body.instanceMatrix.needsUpdate = true;
    return sole;
  };
}
