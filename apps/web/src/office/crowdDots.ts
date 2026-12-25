import { Color, InstancedMesh, Matrix4, Quaternion, Vector3 } from 'three';

/** t-6313 step 8: past this many buildings, a campus with none chosen draws each agent as a few blocks in one shared batch. */
export const CAMPUS_DETAIL_LIMIT = 4;

/** Whether figures are drawn in full: on a floor, with a building chosen, or on a campus of at most CAMPUS_DETAIL_LIMIT buildings. */
export function fullFigures(buildings: number, chosen: boolean) {
  return chosen || buildings <= CAMPUS_DETAIL_LIMIT;
}

/** One agent at campus scale, in the figure's own frame (its feet at 0): body, head and the state mark above it. */
export const DOT_PARTS = [
  { at: [0, 0.6, 0], size: [0.48, 0.74, 0.34] },
  { at: [0, 1.1, 0], size: [0.4, 0.34, 0.36] },
  { at: [0, 1.53, 0], size: [0.21, 0.11, 0.21] },
] as const;
export const DOT_STATE_PART = 2;

// At campus distance a working figure carries a steady horizontal bar. Both renderers use
// the same two transforms for the existing block, even with motion paused.
const mark = DOT_PARTS[DOT_STATE_PART];
const normalMark = new Matrix4().makeScale(...mark.size).setPosition(...mark.at);
const workingMark = new Matrix4().makeScale(1.12, 0.24, 0.44).setPosition(0, 1.65, 0);
export const campusMark = (working: boolean) => working ? workingMark : normalMark;

export interface DotColours { body: Color; head: Color; state: Color }

/**
 * Every agent of a detailed-out campus in one InstancedMesh, `DOT_PARTS.length` instances each: one draw call (and one in the
 * shadow pass) for the whole crowd instead of three per figure. The figures keep their logic; this only follows them.
 */
export class CrowdDots {
  private readonly base = new Matrix4();
  private readonly part = new Matrix4();
  private readonly turn = new Quaternion();
  private readonly up = new Vector3(0, 1, 0);
  private readonly size = new Vector3(1, 1, 1);
  private readonly locals = DOT_PARTS.map(({ at, size }) =>
    new Matrix4().makeScale(size[0], size[1], size[2]).setPosition(at[0], at[1], at[2]));
  private dirty = false;

  /** `mesh` holds `DOT_PARTS.length` instances per agent, made from `CrowdDots.parts` (the scene's Blocks.figure shares its geometry
   *  and material with the figures'). */
  constructor(readonly mesh: InstancedMesh) {}

  static parts(colours: readonly DotColours[]) {
    const parts: [number, number, number, number, number, number, Color][] = [];
    for (const { body, head, state } of colours) {
      for (const [i, { at, size }] of DOT_PARTS.entries()) {
        parts.push([at[0], at[1], at[2], size[0], size[1], size[2], i === 0 ? body : i === 1 ? head : state]);
      }
    }
    return parts;
  }

  /** Moves agent `index`'s blocks to a figure standing at `position`, turned `heading` about the vertical, `scale` its size (a hot-desk
   *  bench's figures are smaller, t-6313 step 9). */
  place(index: number, position: Vector3, heading: number, scale = 1, working = false) {
    this.turn.setFromAxisAngle(this.up, heading);
    this.base.compose(position, this.turn, this.size.setScalar(scale));
    this.locals[DOT_STATE_PART] = campusMark(working);
    for (let i = 0; i < this.locals.length; i++) {
      this.mesh.setMatrixAt(index * this.locals.length + i, this.part.multiplyMatrices(this.base, this.locals[i]!));
    }
    this.dirty = true;
  }

  /** Paints agent `index`'s state mark, in place. */
  paint(index: number, state: Color) {
    this.mesh.setColorAt(index * this.locals.length + DOT_STATE_PART, state);
    if (this.mesh.instanceColor) this.mesh.instanceColor.needsUpdate = true;
  }

  /** Hands this frame's moves to the GPU, once. */
  flush() {
    if (!this.dirty) return;
    this.mesh.instanceMatrix.needsUpdate = true;
    this.dirty = false;
  }
}
