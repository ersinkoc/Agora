import { Box3, PerspectiveCamera, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { campusGrid, fitCampus, PARK_D, PARK_W, POST_SETBACK, perimeterGardens } from './campusPlan';
import { gardenLayout } from './garden';

describe('campus grid', () => {
  it('uses a compact site for one machine and square blocks for four and nine', () => {
    expect(campusGrid(1, false, false).width).toBe(32);
    expect(new Set(campusGrid(4, false, false).lots.map((lot) => lot.z)).size).toBe(2);
    expect(new Set(campusGrid(9, false, false).lots.map((lot) => lot.z)).size).toBe(3);
  });

  it('keeps the mail trunk beyond the walkable garden deck in every campus row', () => {
    for (const seats of [9, 24, 36]) {
      const deck = gardenLayout(seats).deck;
      const front = deck.z + deck.depth / 2;
      for (const count of [1, 4, 9, 12]) {
        const { lots, courtZ } = campusGrid(count, false, false, front);
        for (const lot of lots) expect(courtZ - POST_SETBACK - 0.48).toBeGreaterThan(lot.z + front);
      }
    }
  });

  it('puts gardens within the plaza and clear of all mail tracks and machine lots', () => {
    for (let count = 0; count <= 12; count++) {
      const campus = campusGrid(count, false, false);
      const mailZ = campus.courtZ - POST_SETBACK;
      const gardens = perimeterGardens(campus);
      expect(gardens.length).toBeGreaterThan(0);
      for (const { x, z } of gardens) {
        expect(Math.abs(x) + PARK_W / 2).toBeLessThan(campus.width / 2);
        expect(Math.abs(z - campus.centerZ) + PARK_D / 2).toBeLessThan(campus.depth / 2);
        expect(Math.abs(z - mailZ)).toBeGreaterThan(PARK_D / 2);
        for (const lot of campus.lots) {
          expect(Math.abs(x - lot.x) >= PARK_W / 2 + 8.4 ||
            Math.abs(z - (lot.z + 1.15)) >= PARK_D / 2 + 8.1).toBe(true);
          expect(Math.abs(x - (lot.x + 7.55)) >= PARK_W / 2 + 0.55 ||
            z + PARK_D / 2 <= lot.z + 4.65 ||
            z - PARK_D / 2 >= mailZ).toBe(true);
        }
      }
    }
  });
});

describe('campus camera', () => {
  it.each([0.45, 1.65])('fits a tall building and the grounds with aspect %s', (aspect) => {
    const base = new Box3(new Vector3(-19, -1, -24), new Vector3(19, 0, 29));
    const tower = new Box3(new Vector3(-16, 0, -14), new Vector3(-2, 15, -3));
    const hall = new Box3(new Vector3(4, 0, 14), new Vector3(14, 6, 25));
    const combined = base.clone().union(tower).union(hall);
    const center = combined.getCenter(new Vector3());
    const view = new Vector3(0.64, 1.05, 1.16).normalize();
    const right = new Vector3(0, 1, 0).cross(view).normalize();
    const up = new Vector3().crossVectors(view, right);
    const padding = 0.79;
    const slope = Math.tan(35 * Math.PI / 360) * padding;
    const boxes = [base, tower, hall];
    const { target, distance } = fitCampus(boxes, center, view, right, up, slope * aspect, slope);
    expect(distance).toBeLessThan(fitCampus([combined], center, view, right, up, slope * aspect, slope).distance);

    const camera = new PerspectiveCamera(35, aspect, 0.1, 750);
    camera.position.copy(target).addScaledVector(view, distance);
    camera.lookAt(target);
    camera.updateMatrixWorld();
    for (const { min, max } of boxes) {
      for (const x of [min.x, max.x]) for (const y of [min.y, max.y]) for (const z of [min.z, max.z]) {
        const projected = new Vector3(x, y, z).project(camera);
        expect(Math.abs(projected.x)).toBeLessThanOrEqual(padding + 1e-8);
        expect(Math.abs(projected.y)).toBeLessThanOrEqual(padding + 1e-8);
      }
    }
  });

  // t-3145: a short canvas keeps room above the buildings for their tags; the bottom keeps its margin.
  it.each([0.45, 1.65])('keeps room on top with aspect %s', (aspect) => {
    const base = new Box3(new Vector3(-19, -1, -24), new Vector3(19, 0, 29));
    const tower = new Box3(new Vector3(-16, 0, -14), new Vector3(-2, 15, -3));
    const boxes = [base, tower];
    const center = base.clone().union(tower).getCenter(new Vector3());
    const view = new Vector3(0.64, 1.05, 1.16).normalize();
    const right = new Vector3(0, 1, 0).cross(view).normalize();
    const up = new Vector3().crossVectors(view, right);
    const half = Math.tan(35 * Math.PI / 360);
    const [padding, roof] = [0.79, 0.55];
    const { target, distance } = fitCampus(boxes, center, view, right, up, half * padding * aspect, half * padding, half * roof);
    const camera = new PerspectiveCamera(35, aspect, 0.1, 750);
    camera.position.copy(target).addScaledVector(view, distance);
    camera.lookAt(target);
    camera.updateMatrixWorld();
    let [highest, lowest] = [-Infinity, Infinity];
    for (const { min, max } of boxes) {
      for (const x of [min.x, max.x]) for (const y of [min.y, max.y]) for (const z of [min.z, max.z]) {
        const projected = new Vector3(x, y, z).project(camera);
        expect(Math.abs(projected.x)).toBeLessThanOrEqual(padding + 1e-8);
        highest = Math.max(highest, projected.y);
        lowest = Math.min(lowest, projected.y);
      }
    }
    expect(highest).toBeLessThanOrEqual(roof + 1e-8);
    expect(lowest).toBeGreaterThanOrEqual(-padding - 1e-8);
    // The default (no slopeTop) is the old fit, unchanged.
    expect(fitCampus(boxes, center, view, right, up, half * padding * aspect, half * padding))
      .toEqual(fitCampus(boxes, center, view, right, up, half * padding * aspect, half * padding, half * padding));
  });
});
