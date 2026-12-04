import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CAT_RADIUS, courtyardCatRoute, officeCatRoute } from './cat';
import { pavilionFurniture, pavilionFront } from './campusPlan';
import { BASE_FLOOR_Y, floorObstacles, insideFloor, type WalkObstacle } from './floorPlan';
import { clearSegment, type MeasuredRoute } from './navigation';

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

  it('stays on the forecourt without crossing a bench, lantern or pillar', () => {
    const hub = new Vector3(0, 0.5, 27);
    const route = courtyardCatRoute(hub);
    expect(route).toBeDefined();
    for (const point of checkRoute(route!, hub, pavilionFurniture)) {
      expect(point.z).toBeLessThan(pavilionFront - CAT_RADIUS);
    }
  });
});
