import { Box3, Color, Group, InstancedMesh, Matrix4, MeshBasicMaterial, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { buildingCore, officeGarden, plaza } from './campus';
import { BASE_FLOOR_Y } from './floorPlan';
import { GARDEN_Y, LIFT_BRIDGE_END, LIFT_X, LIFT_Z, gardenLayout, gardenPosition, gardenRoutes, inLift, moveInGarden, type LiftUse } from './garden';
import { LIFT_GATE_GAP, LIFT_GROUND_LANDING_OFFSET, LIFT_LANDING_TOP, LiftCabin, liftRideHeight } from './lift';
import { Blocks, LEVEL_H, officeFloor, type Palette } from './scenery';

const lot = new Vector3();
const floor = new Vector3(0, BASE_FLOOR_Y + 2 * LEVEL_H, -1.8);
const paths = gardenRoutes(floor, lot, 3, 0);
const route = paths.lift!;

describe('the garden lift', () => {
  it('brings the empty platform to an upper landing before letting the rider reach the shaft', () => {
    const cabin = new LiftCabin(GARDEN_Y);
    const hold = route.boardAt - LIFT_GATE_GAP;
    let distance = hold - 0.02;
    for (let frame = 0; frame < 20; frame++) distance = cabin.advance(route, distance, distance + 0.10, 1 / 30);
    expect(distance).toBe(hold);
    expect(cabin.height).toBeGreaterThan(GARDEN_Y);
    expect(cabin.height).toBeLessThan(route.upper);
    for (let frame = 0; frame < 60 && cabin.height < route.upper; frame++) {
      distance = cabin.advance(route, distance, distance + 0.10, 1 / 30);
    }
    expect(cabin.height).toBe(route.upper);
    expect(distance).toBeGreaterThan(hold);
    expect(distance).toBeLessThan(route.boardAt);
  });

  it('carries the rider from the garden and can reverse inside the shaft', () => {
    const cabin = new LiftCabin(route.upper);
    const hold = route.groundAt + LIFT_GATE_GAP;
    let distance = cabin.advance(route, hold + 0.02, hold - 0.08, 1 / 30);
    expect(distance).toBe(hold);
    for (let frame = 0; frame < 45 && cabin.height !== GARDEN_Y; frame++) {
      distance = cabin.advance(route, distance, distance - 0.07, 1 / 30);
    }
    expect(cabin.height).toBeCloseTo(GARDEN_Y);
    let at = route.groundAt - (route.groundAt - route.boardAt) / 3;
    cabin.advance(route, route.groundAt, at, 1 / 30);
    expect(cabin.height).toBeCloseTo(liftRideHeight(route, at)!);
    at = cabin.advance(route, at, at + 0.15, 1 / 30);
    expect(cabin.height).toBeCloseTo(liftRideHeight(route, at)!);
    expect(cabin.height).toBeLessThan(route.upper);
  });

  it.each([0, 36])('keeps the platform clear and indicates its landing with %i garden places', (seats) => {
    const b = new Blocks();
    const stone = new Color('#75767a');
    const ink = new Color('#171721');
    const accent = new Color('#cb93d5');
    const palette: Palette = {
      shadow: ink, line: ink, stone, foliage: stone, wood: ink, lane: ink, muted: stone, porcelain: stone, lamp: stone,
      accent, panel: ink, houses: [stone, stone, stone], back: ink, slab: stone, ink, mint: stone,
      machine: { sky: stone, mint: stone, violet: stone, teal: stone }, suit: [stone], daylight: false, water: stone, litGlass: stone,
      states: { idle: stone, working: accent, 'needs-you': accent, finished: stone, unknown: ink },
    };
    const view = officeGarden(b, palette, lot, stone, 3, gardenLayout(seats), true);
    plaza(b, palette, [lot], 20, 22, 0, false, []);
    buildingCore(b, palette, lot, 3, { profile: 1, facade: stone }, true, false);
    for (let level = 0; level < 3; level++) {
      const origin = new Vector3(0, BASE_FLOOR_Y + level * LEVEL_H, -level * 0.9);
      officeFloor(b, palette, origin, undefined, 0, true, false, stone);
    }
    const staticModel = new Group();
    b.flush(staticModel);
    const matrix = new Matrix4();
    const swept = new Box3();
    const box = new Box3();
    const bounds = (mesh: InstancedMesh, index: number) => {
      mesh.getMatrixAt(index, matrix);
      return box.setFromArray([-0.5, -0.5, -0.5, 0.5, 0.5, 0.5]).applyMatrix4(matrix);
    };
    for (let index = 0; index < view.car.count; index++) {
      const part = bounds(view.car, index);
      expect(part.min.z).toBeGreaterThan(LIFT_BRIDGE_END - LIFT_Z);
      expect(part.max.z).toBeLessThan(LIFT_GROUND_LANDING_OFFSET);
      expect(part.max.y).toBeLessThan(0.00001);
      swept.union(part);
    }
    swept.translate(view.car.position);
    swept.max.y += route.upper - GARDEN_Y;
    const solids = staticModel.children[0] as InstancedMesh;
    for (let index = 0; index < solids.count; index++) {
      const solid = bounds(solids, index);
      expect(swept.intersectsBox(solid), `solid instance ${index} at ${matrix.elements.slice(12, 15)}`).toBe(false);
    }
    const lights = staticModel.children.find((child): child is InstancedMesh =>
      child instanceof InstancedMesh && child.material instanceof MeshBasicMaterial && !child.material.transparent)!;
    const lamps: number[] = [];
    for (let index = 0; index < lights.count; index++) {
      lights.getMatrixAt(index, matrix);
      if (Math.abs(matrix.elements[12]! - LIFT_X + 0.64) < 0.00001) lamps.push(index);
    }
    expect(lamps).toHaveLength(4);
    const color = new Color();
    const litCount = () => lamps.filter((lamp) => {
      lights.getColorAt(lamp, color);
      return color.getHex() === accent.clone().lerp(stone, 0.38).getHex();
    }).length;
    const readyHeight = BASE_FLOOR_Y + LIFT_LANDING_TOP;
    view.draw(readyHeight);
    expect(view.car.position.y).toBe(readyHeight);
    expect(litCount()).toBe(1);
    lights.getColorAt(lamps[1]!, color);
    expect(color.getHex()).toBe(accent.clone().lerp(stone, 0.38).getHex());
    view.draw(readyHeight + 0.5);
    expect(view.car.position.y).toBe(readyHeight + 0.5);
    expect(litCount()).toBe(0);
    b.dispose();
  });

  it('serves opposite-direction queues after one call repositions an empty car', () => {
    const cabin = new LiftCabin(GARDEN_Y);
    const outbound = { gardens: paths, home: paths.commute.points[0]!, resting: true, trip: { commute: route.from - 0.03, loop: 0 } };
    const lower = gardenRoutes(new Vector3(0, BASE_FLOOR_Y, 0), lot, 3, 1);
    const returning = { gardens: lower, home: lower.commute.points[0]!, resting: false, trip: gardenPosition(lower, true, 0, 3) };
    const lift: LiftUse = { walkers: [outbound, returning], cabin };
    let returningRode = false;
    for (let frame = 0; frame < 610; frame++) {
      for (const walker of lift.walkers) moveInGarden(walker.gardens, walker.trip, walker.resting, 1 / 30, lift);
      if (inLift(lower, returning.trip)) returningRode = true;
      for (const walker of lift.walkers) {
        const height = liftRideHeight(walker.gardens.lift, walker.trip.commute);
        if (height !== undefined) {
          expect(lift.rider).toBe(walker.trip);
          expect(cabin.height).toBeCloseTo(height);
        }
      }
    }
    expect(returningRode).toBe(true);
    expect(returning.trip.commute).toBe(0);
    expect(outbound.trip.commute).toBe(paths.commute.length);
  });
});
