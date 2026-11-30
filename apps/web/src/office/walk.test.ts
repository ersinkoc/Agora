import { describe, expect, it } from 'vitest';
import { deskPosition, floorObstacles, FLOOR_D } from './floorPlan';
import { canStand, entrance, lookAround, walkStep, type WalkInput } from './walk';

describe('walking a project floor', () => {
  it('starts in the aisle on empty and full floors', () => {
    const { x, z } = entrance();
    for (let desks = 0; desks <= 9; desks++) expect(canStand(x, z, floorObstacles(desks))).toBe(true);
  });

  it('allows travel the length of the aisle and keeps the visitor within the floor', () => {
    const obstacles = floorObstacles(9);
    const move = new Set<WalkInput>(['forward']);
    let pose = entrance();
    for (let frame = 0; frame < 360; frame++) pose = walkStep(pose, move, 1 / 60, obstacles);
    expect(pose.x).toBe(entrance().x);
    expect(pose.z).toBeLessThan(-4.6);
    expect(pose.z).toBeGreaterThan(-FLOOR_D / 2);
    expect(canStand(pose.x, pose.z, obstacles)).toBe(true);
  });

  it('stops at a desk even after a stalled frame and slides parallel to the obstacle', () => {
    const { x, z } = deskPosition(2);
    const obstacles = floorObstacles(3);
    const pose = { x: x + 1.1, z: z - 0.35, yaw: 0, pitch: 0 };
    const moved = walkStep(pose, new Set(['left', 'forward']), 10, obstacles);
    expect(moved.x).toBe(pose.x);
    expect(moved.z).toBeLessThan(pose.z);
    expect(canStand(moved.x, moved.z, obstacles)).toBe(true);
  });

  it('does not make diagonal steps faster and stops a look short of vertical', () => {
    const diagonal = walkStep(entrance(), new Set(['forward', 'right']), 0.04, []);
    const forward = walkStep(entrance(), new Set(['forward']), 0.04, []);
    expect(Math.hypot(diagonal.x - entrance().x, diagonal.z - entrance().z)).toBeCloseTo(entrance().z - forward.z);
    expect(lookAround(entrance(), 40, -1800).pitch).toBeLessThan(Math.PI / 2);
    expect(lookAround(entrance(), 40, 1800).pitch).toBeGreaterThan(-Math.PI / 2);
  });
});
