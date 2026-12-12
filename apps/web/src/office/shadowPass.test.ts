import { describe, expect, it } from 'vitest';
import { SHADOW_MOVE, SHADOW_REFRESH_MS, SHADOW_TURN, ShadowMarks } from './shadowPass';

/** One frame: note the casters, ask, and commit when a pass is due (as the scene's tick does). */
function frame(marks: ShadowMarks, now: number, casters: readonly [string, number, number, number, number?][]) {
  marks.begin();
  for (const [key, x, y, z, turn] of casters) marks.note(key, x, y, z, turn);
  const due = marks.due(now);
  if (due) marks.commit(now);
  return due;
}

describe('the shadow map follows real movement (t-6313 step 6)', () => {
  it('passes on the first frame, then not while the casters keep still, and again once a second', () => {
    const marks = new ShadowMarks();
    expect(frame(marks, 0, [['a', 0, 0, 0]])).toBe(true);
    expect(frame(marks, 33, [['a', 0, 0, 0]])).toBe(false);
    expect(frame(marks, 500, [['a', 0.001, 0, 0]])).toBe(false);
    expect(frame(marks, SHADOW_REFRESH_MS, [['a', 0, 0, 0]])).toBe(true);
  });

  it('passes when a caster moves or turns past the threshold since the last pass, small steps adding up', () => {
    const marks = new ShadowMarks();
    frame(marks, 0, [['a', 0, 0, 0, 0]]);
    const step = SHADOW_MOVE * 0.6;
    expect(frame(marks, 33, [['a', step, 0, 0, 0]])).toBe(false);
    // Measured from the last pass, not the last frame: two small steps are one real move.
    expect(frame(marks, 66, [['a', step * 2, 0, 0, 0]])).toBe(true);
    expect(frame(marks, 99, [['a', step * 2, 0, 0, SHADOW_TURN * 0.5]])).toBe(false);
    expect(frame(marks, 132, [['a', step * 2, 0, 0, SHADOW_TURN * 1.5]])).toBe(true);
    expect(frame(marks, 165, [['a', step * 2, SHADOW_MOVE * 1.1, 0, SHADOW_TURN * 1.5]])).toBe(true);
  });

  it('passes when a caster comes or goes', () => {
    const marks = new ShadowMarks();
    frame(marks, 0, [['a', 0, 0, 0]]);
    expect(frame(marks, 33, [['a', 0, 0, 0], ['b', 5, 0, 5]])).toBe(true);
    expect(frame(marks, 66, [['a', 0, 0, 0], ['b', 5, 0, 5]])).toBe(false);
    expect(frame(marks, 99, [['b', 5, 0, 5]])).toBe(true);
    expect(frame(marks, 132, [['b', 5, 0, 5]])).toBe(false);
  });

  it('passes on a frame something touched (a flight) without keeping a mark for it', () => {
    const marks = new ShadowMarks();
    frame(marks, 0, [['a', 0, 0, 0]]);
    marks.begin();
    marks.note('a', 0, 0, 0);
    marks.touch();
    expect(marks.due(33)).toBe(true);
    marks.commit(33);
    expect(frame(marks, 66, [['a', 0, 0, 0]])).toBe(false);
  });
});
