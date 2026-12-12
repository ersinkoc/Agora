import { Color, InstancedMesh, Matrix4, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CAT_RADIUS, CatPatrol, courtyardCatRoute, officeCat, officeCatRoute } from './cat';
import { pavilionFurniture, pavilionFront } from './campusPlan';
import { BASE_FLOOR_Y, catCushion, floorObstacles, insideFloor, type WalkObstacle } from './floorPlan';
import { Blocks, type Palette } from './scenery';
import { clearSegment, placeOnRoute, type MeasuredRoute } from './navigation';

function checkRoute(route: MeasuredRoute, origin: Vector3, furniture: readonly WalkObstacle[]) {
  expect(route.length).toBeGreaterThan(4);
  expect(route.points.at(-1)).toEqual(route.points[0]);
  const points = route.points.map((point) => point.clone().sub(origin));
  for (const [index, point] of points.entries()) {
    if (index > 0) expect(clearSegment(points[index - 1]!, point, furniture, CAT_RADIUS)).toBe(true);
  }
  return points;
}

describe('the office cat', () => {
  it('can make the circuit around furniture on every visible floor layout', () => {
    const floor = new Vector3(12, BASE_FLOOR_Y, 27);
    for (let desks = 0; desks <= 9; desks++) {
      const route = officeCatRoute(floor, desks);
      expect(route, `floor with ${desks} desks`).toBeDefined();
      for (const point of checkRoute(route!, floor, floorObstacles(desks))) {
        expect(insideFloor(point.x, point.z, CAT_RADIUS)).toBe(true);
      }
    }
  });

  it('naps on the cushion, looks around at the next stop, and freezes when paused', () => {
    const floor = new Vector3(12, BASE_FLOOR_Y, 27);
    const route = officeCatRoute(floor, 9)!;
    const patrol = new CatPatrol(route);
    const position = new Vector3();
    patrol.advance(0.9, position);
    expect(position.x).toBeCloseTo(floor.x + catCushion.x);
    expect(position.z).toBeCloseTo(floor.z + catCushion.z);
    expect(patrol.sleeping).toBe(1);
    patrol.advance(0, position);
    expect(patrol.time).toBe(0.9);
    expect(patrol.sleeping).toBe(1);
    const watch = route.stops[1]!;
    patrol.advance(watch.begins + 0.65 - patrol.time, position);
    expect(patrol.sleeping).toBe(0);
    expect(patrol.watching).toBe(1);
    expect(position.distanceTo(placeOnRoute(route, watch.distance, new Vector3()))).toBeLessThan(0.00001);
  });

  it('wakes without jumping or entering a deeper nap when an agent approaches', () => {
    const route = officeCatRoute(new Vector3(), 9)!;
    const patrol = new CatPatrol(route);
    const position = new Vector3();
    patrol.advance(0.24, position);
    const startingPose = patrol.sleeping;
    const cushion = position.clone();
    patrol.wake(position);
    expect(patrol.sleeping).toBeCloseTo(startingPose);
    expect(patrol.animationTime).toBe(0.24);
    expect(position).toEqual(cushion);
    const afterWake = patrol.time;
    patrol.wake(position);
    expect(patrol.time).toBeCloseTo(afterWake);
    patrol.advance(0.28, position);
    expect(patrol.stopped).toBe(false);
    expect(position.distanceTo(cushion)).toBeGreaterThan(0);
    expect(position.distanceTo(cushion)).toBeLessThan(0.04);
  });

  it('keeps animated body parts inside the navigation radius and above the ground', () => {
    const route = officeCatRoute(new Vector3(), 9)!;
    const b = new Blocks();
    const color = new Color('#917e85');
    const palette = { suit: [color, color], wood: color, ink: color, porcelain: color, accent: color, shadow: color } as Palette;
    const cat = officeCat(b, palette, route, new CatPatrol(route));
    const mesh = cat.model.children[1] as InstancedMesh;
    const matrix = new Matrix4();
    const corner = new Vector3();
    const position = new Vector3();
    for (let frame = 0; frame < 360; frame++) {
      cat.patrol.advance(route.duration / 360, position);
      cat.draw(position);
      for (let n = 0; n < mesh.count; n++) {
        mesh.getMatrixAt(n, matrix);
        for (const x of [-0.5, 0.5]) for (const y of [-0.5, 0.5]) for (const z of [-0.5, 0.5]) {
          corner.set(x, y, z).applyMatrix4(matrix);
          expect(corner.x * corner.x + corner.z * corner.z).toBeLessThan(CAT_RADIUS * CAT_RADIUS);
          expect(corner.y).toBeGreaterThanOrEqual(-0.00001);
        }
      }
    }
    const version = mesh.instanceMatrix.version;
    cat.patrol.advance(0, position);
    cat.draw(position);
    expect(mesh.instanceMatrix.version).toBe(version);
    b.dispose();
  });

  it('stays on the forecourt without crossing a bench, lantern or pillar', () => {
    const hub = new Vector3(0, 0.5, 27);
    const route = courtyardCatRoute(hub);
    expect(route).toBeDefined();
    for (const point of checkRoute(route!, hub, pavilionFurniture)) {
      expect(point.z).toBeLessThan(pavilionFront - CAT_RADIUS);
    }
  });
});

describe('the cat in a quiet office (t-6313 step 5)', () => {
  const hub = new Vector3(0, 0, 0);
  const route = courtyardCatRoute(hub)!;
  const at = new Vector3();

  it('walks on to its next stop, stays there and falls asleep, then wakes and goes on when the office stirs', () => {
    const patrol = new CatPatrol(route, 0);
    for (let frame = 0; frame < 30 * 60 && !patrol.stopped; frame++) patrol.advance(1 / 30, at, true);
    expect(patrol.stopped).toBe(true);
    expect(patrol.asleep).toBe(false);
    const stop = at.clone();
    for (let frame = 0; frame < 30 * 10; frame++) patrol.advance(1 / 30, at, true);
    expect(patrol.asleep).toBe(true);
    expect(patrol.sleeping).toBe(1);
    expect(at).toEqual(stop);
    for (let frame = 0; frame < 30 * 10; frame++) patrol.advance(1 / 30, at, false);
    expect(patrol.asleep).toBe(false);
    expect(at.distanceTo(stop)).toBeGreaterThan(0.1);
  });

  it('never stays still while the office stirs', () => {
    const patrol = new CatPatrol(route, 0);
    const start = new Vector3();
    patrol.advance(0, start);
    for (let frame = 0; frame < 30 * 30; frame++) patrol.advance(1 / 30, at, false);
    expect(patrol.asleep).toBe(false);
  });
});
