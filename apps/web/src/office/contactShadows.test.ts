import { Color, Matrix4, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { ContactShadows, contactSurfaces, overGardenDeck } from './contactShadows';
import { DESK_MAT_TOP } from './floorPlan';
import { GARDEN_Y, GARDEN_Z, gardenRoutes } from './garden';
import { placeOnRoute } from './navigation';
import { Blocks } from './scenery';

function sample() {
  const b = new Blocks();
  const floor = new Vector3(18, 4.07, -8.5);
  const lot = new Vector3(18, 0, -7.6);
  const batch = b.contactShadowBatch(2, new Color());
  const shadows = new ContactShadows(batch);
  const surface = contactSurfaces(floor, lot);
  const matrix = new Matrix4();
  return { b, floor, lot, batch, surface, shadows,
    values: (slot: number) => batch.getMatrixAt(slot, matrix).elements.slice() };
}

describe('Office contact shadows', () => {
  it('projects above a desk mat and on the garden at their independent heights', () => {
    const { b, floor, lot, shadows, surface, values } = sample();
    shadows.place(0, floor.x, floor.y, floor.z, surface);
    shadows.place(1, lot.x - 3.14, GARDEN_Y, lot.z + GARDEN_Z, surface);
    const desk = values(0);
    const garden = values(1);
    expect(desk[13]).toBeCloseTo(floor.y + DESK_MAT_TOP + 0.004);
    expect(garden[13]).toBeCloseTo(GARDEN_Y);
    expect(garden[12]).toBeCloseTo(lot.x - 3.14 + 0.10);
    expect(overGardenDeck(lot.x - 3.14, GARDEN_Y, lot.z + GARDEN_Z, surface)).toBe(true);
    b.dispose();
  });

  it('fits the entire ellipse on the deck edge and hides it in the lift', () => {
    const { b, floor, lot, shadows, surface, values } = sample();
    const edge = surface.garden.minX;
    shadows.place(0, edge + 0.05, GARDEN_Y, lot.z + GARDEN_Z, surface);
    const garden = values(0);
    expect(garden[12]! - garden[0]! / 2).toBeCloseTo(edge);
    const { commute } = gardenRoutes(floor, lot, 2, 1);
    const lift = commute.points.findIndex((point, index) => index > 0 && point.y < commute.points[index - 1]!.y);
    const point = placeOnRoute(commute, (commute.ends[lift - 2]! + commute.ends[lift - 1]!) / 2, new Vector3());
    expect(point.y).toBeGreaterThan(GARDEN_Y);
    expect(point.y).toBeLessThan(floor.y);
    expect(overGardenDeck(point.x, point.y, point.z, surface)).toBe(false);
    shadows.place(0, point.x, point.y, point.z, surface);
    expect(values(0)[0]).toBe(0);
    expect(values(0)[10]).toBe(0);
    b.dispose();
  });

  it('uploads once for the whole batch and skips stationary positions', () => {
    const { b, floor, lot, batch, shadows, surface } = sample();
    const version = batch.instanceMatrix.version;
    shadows.place(0, floor.x, floor.y, floor.z, surface);
    shadows.place(1, lot.x - 3.21, GARDEN_Y, lot.z + GARDEN_Z, surface);
    shadows.flush();
    expect(batch.instanceMatrix.version).toBe(version + 1);
    shadows.place(1, lot.x - 3.21, GARDEN_Y, lot.z + GARDEN_Z, surface);
    shadows.flush();
    expect(batch.instanceMatrix.version).toBe(version + 1);
    b.dispose();
  });
});
