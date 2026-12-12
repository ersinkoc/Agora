/** t-6313 step 6 (review P1 (2)): the sun's shadow map is rendered again only when something that casts a shadow really moved since
 *  the last pass, and at least once a second while motion runs (a pose that changes in place: sitting down, turning to the board).
 *  Before this every animated frame re-rendered it: about 40% of the draw calls and half the triangles of each frame (perf window,
 *  docs/reviews/2026-12-11-office-review.md). A figure typing at its desk moves its hands by millimetres; the contact shadows under
 *  the figures (contactShadows.ts) and under the cat (t-6425, which casts no shadow-map shadow) follow every frame anyway. */

/** Metres a caster has to move since the last pass to need a new one. */
export const SHADOW_MOVE = 0.03;
/** Radians a caster has to turn since the last pass. */
export const SHADOW_TURN = 0.05;
/** At most this long between passes while motion runs. */
export const SHADOW_REFRESH_MS = 1000;

/** Where each moving caster was at the last shadow pass. Per frame: `note` every caster, then `due`; after a frame whose shadow map
 *  was rendered, `commit`. Keeps its arrays from frame to frame: no allocation once every caster has been seen. */
export class ShadowMarks {
  private marks = new Map<string, Float64Array>();
  private current = new Map<string, Float64Array>();
  private seen = new Set<string>();
  private moved = false;
  private last = -Infinity;

  /** Starts a frame. */
  begin() {
    this.seen.clear();
    this.moved = false;
  }

  /** A caster's place and heading this frame. */
  note(key: string, x: number, y: number, z: number, turn = 0) {
    this.seen.add(key);
    let now = this.current.get(key);
    if (!now) {
      now = new Float64Array(4);
      this.current.set(key, now);
    }
    now[0] = x;
    now[1] = y;
    now[2] = z;
    now[3] = turn;
    const mark = this.marks.get(key);
    if (!mark) {
      this.moved = true;
      return;
    }
    const dx = x - mark[0]!;
    const dy = y - mark[1]!;
    const dz = z - mark[2]!;
    if (dx * dx + dy * dy + dz * dz > SHADOW_MOVE * SHADOW_MOVE || Math.abs(turn - mark[3]!) > SHADOW_TURN) this.moved = true;
  }

  /** Something that casts a shadow moves this frame and is not worth a mark (a flight): the frame needs a pass. */
  touch() {
    this.moved = true;
  }

  /** Whether this frame needs a new shadow map: a caster moved, came or went, or the last pass is a second old. */
  due(now: number) {
    if (this.moved || now - this.last >= SHADOW_REFRESH_MS) return true;
    for (const key of this.marks.keys()) if (!this.seen.has(key)) return true;
    return false;
  }

  /** The shadow map was rendered this frame: what was noted is the new mark. */
  commit(now: number) {
    this.last = now;
    // Deleting the entry being visited is safe in a Map's for…of.
    for (const key of this.marks.keys()) if (!this.seen.has(key)) this.marks.delete(key);
    for (const key of this.seen) {
      const place = this.current.get(key)!;
      let mark = this.marks.get(key);
      if (!mark) {
        mark = new Float64Array(4);
        this.marks.set(key, mark);
      }
      mark.set(place);
    }
    for (const key of this.current.keys()) if (!this.seen.has(key)) this.current.delete(key);
  }
}
