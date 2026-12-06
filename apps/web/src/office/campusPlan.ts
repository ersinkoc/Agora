import { Box3, Vector3 } from 'three';

export const PAVILION_DECK = { x: 0, z: 0.39, width: 8.86, depth: 5.86 };
export const PAVILION_BENCHES = [-2.73, 2.73].map((x) => ({ x, z: 1.66, width: 1.72, depth: 0.56 }));
export const PAVILION_BASE = { x: 0, z: -0.18, width: 4.35, depth: 3.1 };
export const PAVILION_POSTS = [-1.94, 1.94].map((x) => ({ x, z: 1.64, width: 0.105, depth: 0.105 }));
export const PAVILION_LANTERNS = [-3.8, 3.8].map((x) => ({ x, z: 1.31, width: 0.45, depth: 0.45 }));
export const pavilionFurniture = [PAVILION_BASE, ...PAVILION_BENCHES, ...PAVILION_POSTS, ...PAVILION_LANTERNS];
export const pavilionFront = PAVILION_DECK.z + PAVILION_DECK.depth / 2;

export const POST_SETBACK = 3.2;
const GARDEN_TO_MAIL_CLEARANCE = 0.75;

export function campusGrid(count: number, active: boolean, floor: boolean, gardenFront = 0) {
  const columns = Math.max(1, Math.min(4, Math.ceil(Math.sqrt(count))));
  const rows = Math.max(1, Math.ceil(count / columns));
  const lots = Array.from({ length: count }, (_, i) => {
    const row = Math.floor(i / columns);
    const length = Math.min(columns, count - row * columns);
    return new Vector3((i % columns - (length - 1) / 2) * 18, 0, (row - (rows - 1) / 2) * 17);
  });
  const extension = Math.max(0, gardenFront + POST_SETBACK + GARDEN_TO_MAIL_CLEARANCE - 12.7);
  return {
    lots,
    width: floor ? 21 : active ? 29 : Math.max(32, columns * 18 + 2),
    depth: (floor ? 18 : rows * 17 + (active ? 14 : 22)) + extension,
    centerZ: (floor ? 1.1 : 3.6) + extension / 2,
    courtZ: (rows - 1) * 8.5 + 12.7 + extension,
  };
}

export interface GardenPlot { x: number; z: number; grove: boolean }
export const PARK_W = 4.52;
export const PARK_D = 4.92;

/** Reserve lots, the square and the arrival tracks before planting the perimeter. */
export function perimeterGardens({ lots, width, courtZ }: ReturnType<typeof campusGrid>): GardenPlot[] {
  const plots: GardenPlot[] = [];
  const trunk = courtZ - POST_SETBACK;
  const halfW = PARK_W / 2;
  const halfD = PARK_D / 2;
  const occupied = [
    { x: 0, z: courtZ - 0.3, w: 27, d: 6.4 },
    { x: 9.45, z: courtZ + 5.1, w: 9.25, d: 6.2 },
    { x: 0, z: trunk, w: width, d: 1.05 },
    ...lots.flatMap(({ x, z }) => [
      { x, z: z + 1.15, w: 16.8, d: 16.2 },
      { x: x + 7.55, z: (z + 4.65 + trunk) / 2, w: 1.1, d: trunk - z - 4.65 },
    ]),
  ];
  const rows = [...new Set(lots.map((lot) => lot.z)), courtZ + 5.55];
  for (const z of rows) {
    for (const side of [-1, 1]) {
      const x = side * (width / 2 - halfW - 1.05);
      if (occupied.some((area) => Math.abs(x - area.x) < halfW + area.w / 2 && Math.abs(z - area.z) < halfD + area.d / 2)) continue;
      plots.push({ x, z, grove: z < courtZ });
    }
  }
  return plots;
}

/** Fit separate volumes so a tall building does not reserve sky over the rest of the campus. `slopeTop` (default `slopeY`) bounds the
 *  upper edge on its own: a smaller one leaves room above the buildings for their tags (t-3145: a short canvas, a narrow pane's). */
export function fitCampus(boxes: readonly Box3[], center: Vector3, view: Vector3, right: Vector3, up: Vector3, slopeX: number, slopeY: number,
  slopeTop = slopeY) {
  let left = -Infinity;
  let rightEdge = -Infinity;
  let bottom = -Infinity;
  let top = -Infinity;
  const point = new Vector3();
  for (const box of boxes) {
    for (const x of [box.min.x, box.max.x]) {
      for (const y of [box.min.y, box.max.y]) {
        for (const z of [box.min.z, box.max.z]) {
          point.set(x, y, z).sub(center);
          const depth = point.dot(view);
          const horizontal = point.dot(right) / slopeX;
          left = Math.max(left, depth - horizontal);
          rightEdge = Math.max(rightEdge, depth + horizontal);
          bottom = Math.max(bottom, depth - point.dot(up) / slopeY);
          top = Math.max(top, depth + point.dot(up) / slopeTop);
        }
      }
    }
  }
  // The shift along `up` that puts the highest corner on the upper bound and the lowest on the lower one (equal slopes: the midpoint).
  const shift = (top - bottom) / (1 / slopeTop + 1 / slopeY);
  const target = center.clone()
    .addScaledVector(right, (rightEdge - left) * slopeX / 2)
    .addScaledVector(up, shift);
  return { target, distance: Math.max(10, (left + rightEdge) / 2, top - shift / slopeTop) };
}
