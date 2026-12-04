import { DynamicDrawUsage, Group, Matrix4, Vector3 } from 'three';
import { PAVILION_DECK, pavilionFurniture, pavilionFront } from './campusPlan';
import type { FloorPoint } from './floorPlan';
import { floorNavigation, measureRoute, navigation, placeOnRoute, type MeasuredRoute, type FindRoute } from './navigation';
import type { Blocks, Palette } from './scenery';

export const CAT_RADIUS = 0.56; // Includes the tail and enough room for the cat to turn in place.
function circuit(points: readonly FloorPoint[], route: FindRoute, origin: Vector3, y: number) {
  const waypoints = [points[0]!];
  for (let i = 0; i < points.length; i++) {
    const leg = route(points[i]!, points[(i + 1) % points.length]!);
    if (!leg) return undefined;
    waypoints.push(...leg.slice(1));
  }
  return measureRoute(waypoints.map(({ x, z }) => new Vector3(x + origin.x, y, z + origin.z)));
}

export function officeCatRoute(origin: Vector3, desks: number) {
  return circuit([
    { x: 0.92, z: 3.58 }, { x: 1.85, z: 2.12 }, { x: 1.35, z: -1.60 },
    { x: 3.34, z: -3.32 }, { x: 1.24, z: -3.54 }, { x: 1.23, z: 1.84 },
  ], floorNavigation(desks, CAT_RADIUS), origin, origin.y + 0.095);
}

export function courtyardCatRoute(hub: Vector3) {
  const route = navigation(pavilionFurniture, CAT_RADIUS, (x, z) =>
    Math.abs(x) <= PAVILION_DECK.width / 2 - CAT_RADIUS && z >= 1.94 && z <= pavilionFront - CAT_RADIUS);
  return circuit([
    { x: -0.82, z: 1.98 }, { x: 0.82, z: 1.98 }, { x: 2.68, z: 2.59 },
    { x: 0, z: 2.70 }, { x: -2.68, z: 2.59 },
  ], route, hub, 0.152);
}

export function officeCat(b: Blocks, p: Palette, route: MeasuredRoute) {
  const fur = p.suit[1]!.clone().lerp(p.wood, 0.28);
  const stripes = fur.clone().lerp(p.ink, 0.45);
  const cream = p.porcelain.clone().lerp(fur, 0.29);
  const nose = p.ink.clone().lerp(fur, 0.18);
  const face = [
    [0, 0.205, 0.012, 0.37, 0.23, 0.53, fur], [0, 0.325, -0.265, 0.32, 0.23, 0.25, fur],
    [-0.108, 0.47, -0.263, 0.079, 0.13, 0.09, fur], [0.108, 0.47, -0.263, 0.079, 0.13, 0.09, fur],
    [-0.108, 0.467, -0.306, 0.043, 0.072, 0.012, cream], [0.108, 0.467, -0.306, 0.043, 0.072, 0.012, cream],
    [0, 0.279, -0.377, 0.173, 0.072, 0.058, cream], [0, 0.302, -0.409, 0.048, 0.033, 0.025, nose],
    [-0.091, 0.352, -0.389, 0.045, 0.038, 0.022, nose], [0.091, 0.352, -0.389, 0.045, 0.038, 0.022, nose],
    [0, 0.44, -0.262, 0.061, 0.014, 0.117, stripes],
    [0, 0.329, 0.038, 0.28, 0.023, 0.059, stripes], [0, 0.323, 0.153, 0.26, 0.022, 0.058, stripes],
    [0, 0.267, -0.204, 0.305, 0.034, 0.083, p.accent],
  ] as const;
  const paws = [-1, 1].flatMap((side) => [-1, 1].map((end) =>
    [side * 0.127, 0.071, end * 0.168, 0.108, 0.142, 0.126, end < 0 ? cream : fur] as const));
  const tail = [
    [0, 0.287, 0.323, 0.085, 0.083, 0.178, fur], [0, 0.381, 0.395, 0.082, 0.194, 0.085, fur],
    [0, 0.482, 0.398, 0.078, 0.061, 0.081, stripes],
  ] as const;
  const mesh = b.figure([...face, ...paws, ...tail], false, 'bevel');
  mesh.instanceMatrix.setUsage(DynamicDrawUsage);
  mesh.computeBoundingSphere();
  if (mesh.boundingSphere) mesh.boundingSphere.radius += 0.05;
  const matrix = new Matrix4();
  const model = new Group();
  const shadow = b.contactShadowBatch(1, p.shadow);
  shadow.setMatrixAt(0, matrix.makeScale(0.90, 1, 1.22).setPosition(0, 0.002, 0.02));
  model.add(shadow, mesh);
  const next = new Vector3();
  const back = new Vector3();
  let lastDistance = -1;
  const range = { start: face.length * 16, count: (paws.length + tail.length) * 16 };
  const cadencePerUnit = Math.round(route.length / 0.41) * Math.PI * 2 / route.length;
  return {
    model,
    place(distance: number, out: Vector3) { return placeOnRoute(route, distance % route.length, out); },
    draw(distance: number, position: Vector3) {
      model.position.copy(position);
      const along = distance % route.length;
      if (lastDistance === along) return;
      lastDistance = along;
      const cadence = along * cadencePerUnit;
      placeOnRoute(route, (along + 0.12) % route.length, next);
      placeOnRoute(route, (along + route.length - 0.12) % route.length, back);
      model.rotation.y = Math.atan2(back.x - next.x, back.z - next.z);
      for (let i = 0; i < paws.length; i++) {
        const [x, y, z, w, h, d] = paws[i]!;
        const swing = Math.sin(cadence) * (i === 0 || i === 3 ? 1 : -1);
        mesh.setMatrixAt(face.length + i, matrix.makeScale(w, h, d).setPosition(x, y + Math.max(0, swing) * 0.04, z + swing * 0.064));
      }
      for (let i = 0; i < tail.length; i++) {
        const [x, y, z, w, h, d] = tail[i]!;
        mesh.setMatrixAt(face.length + paws.length + i,
          matrix.makeScale(w, h, d).setPosition(x + Math.sin(cadence * 2) * (i + 1) * 0.014, y, z));
      }
      mesh.instanceMatrix.updateRanges[0] = range;
      mesh.instanceMatrix.needsUpdate = true;
    },
  };
}
