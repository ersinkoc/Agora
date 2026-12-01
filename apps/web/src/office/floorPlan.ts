export const FLOOR_W = 12.4;
export const FLOOR_D = 10.1;
export const BASE_FLOOR_Y = 0.42;
export const DESK_MAT_TOP = 0.088;

export function deskPosition(index: number) {
  return { x: -4.58 + (index % 3) * 2.14, z: 2.98 - Math.floor(index / 3) * 2.8 };
}

export interface WalkObstacle {
  x: number;
  z: number;
  width: number;
  depth: number;
}

export function floorObstacles(desks: number): WalkObstacle[] {
  const edges: WalkObstacle[] = [
    { x: 3.95, z: 0.4, width: 2.73, depth: 1.52 }, // meeting table
    { x: 4.37, z: 3.9, width: 2.67, depth: 1.06 }, // sofa
    { x: 4.32, z: 2.68, width: 0.95, depth: 0.75 },
    { x: -3.66, z: -4.37, width: 4.59, depth: 0.99 }, // kitchenette
    { x: 3.42, z: -4.51, width: 4.46, depth: 0.34 }, // board and shelf
    { x: 5.57, z: 2.91, width: 0.58, depth: 0.58 },
    { x: -5.53, z: 4.32, width: 0.51, depth: 0.51 },
  ];
  for (const x of [3.3, 4.6]) {
    for (const z of [-0.82, 1.62]) edges.push({ x, z, width: 0.62, depth: 0.78 });
  }
  for (let i = 0; i < desks; i++) {
    // One footprint for the desk and its chair.
    const { x, z } = deskPosition(i);
    edges.push({ x, z: z - 0.35, width: 1.77, depth: 1.76 });
  }
  if (desks <= 6) {
    edges.push({ x: -3.48, z: -2.45, width: 3.04, depth: 0.86 });
    for (const x of [-4.23, -2.73]) edges.push({ x, z: -1.71, width: 0.54, depth: 0.54 });
  }
  if (desks <= 3) {
    for (const x of [-5, -2.88]) edges.push({ x, z: 0.16, width: 0.84, depth: 0.81 });
    edges.push({ x: -3.94, z: 0.38, width: 0.65, depth: 0.65 });
  }
  return edges;
}
