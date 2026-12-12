export const FLOOR_W = 12.4;
export const FLOOR_D = 10.1;
export const BASE_FLOOR_Y = 0.42;
export const DESK_MAT_TOP = 0.088;
export const FLOOR_DOOR = { x: -5.70, z: 4.52 };
export const BOARD_STOP = { x: 3.4, z: -3.55 };
export const AGENT_RADIUS = 0.46;
export const VISITOR_RADIUS = 0.19;

export interface FloorPoint { x: number; z: number }
export interface WalkObstacle extends FloorPoint { width: number; depth: number }

export const sideWalls = [-1, 1].map((side) => ({
  x: side * (FLOOR_W / 2 - 0.14), z: side < 0 ? -0.56 : 0,
  width: 0.16, depth: FLOOR_D - (side < 0 ? 1.24 : 0.14), side,
}));
const rearWall = { x: 0, z: -4.95, width: FLOOR_W, depth: 0.24 };
export const meetingTable = { x: 3.95, z: 0.4, width: 2.73, depth: 1.52 };
export const meetingChairs = [-1, 1].flatMap((side) =>
  [3.3, 4.6].map((x) => ({ x, z: meetingTable.z + side * 1.22, width: 0.62, depth: 0.78, side })));
/** t-6313 step 9: past its desks, a floor's meeting corner (table and chairs) is a hot-desk bench (bench.ts), and this box its one
 *  walk obstacle. */
export const benchArea = { x: 3.95, z: 0.4, width: 2.73, depth: 3.22 };
export const sofa = { x: 4.37, z: 3.9, width: 2.71, depth: 1.10 };
export const coffeeTable = { x: 4.32, z: 2.68, width: 0.95, depth: 0.75 };
export const kitchenette = { x: -3.66, z: -4.35, width: 4.59, depth: 0.97 };
export const equipmentCabinet = { x: -0.37, z: -4.57, width: 1.38, depth: 0.50 };
export const taskBoard = { x: 3.42, z: -4.45, width: 4.46, depth: 0.50 };
export const draftingTable = { x: -3.48, z: -2.45, width: 3.04, depth: 0.86 };
export const draftingStools = [-4.23, -2.73].map((x) => ({ x, z: -1.71, width: 0.54, depth: 0.54 }));
export const readingChairs = [-5, -2.88].map((x) => ({ x, z: 0.16, width: 0.84, depth: 0.81 }));
export const readingTable = { x: -3.94, z: 0.38, width: 0.65, depth: 0.65 };
export const floorPlants = [{ x: 5.57, z: 2.91, scale: 0.83 }, { x: 1.97, z: 4.27, scale: 0.72 }];
export const catCushion = { x: 4.65, z: -2.40 };
export const catWater = { x: 5.52, z: -2.38, width: 0.32, depth: 0.32 };
export const DESK_TOP = { width: 1.77, depth: 0.96, z: -0.72 };
export const DESK_STANDING_Z = 0.27;

export function deskPosition(index: number) {
  return { x: -4.58 + (index % 3) * 2.14, z: 2.98 - Math.floor(index / 3) * 2.8 };
}

export function deskFootprint(index: number): WalkObstacle {
  const { x, z } = deskPosition(index);
  return { x, z: z + DESK_TOP.z, width: DESK_TOP.width, depth: DESK_TOP.depth };
}

export function floorObstacles(desks: number, bench = false): WalkObstacle[] {
  const obstacles = [
    rearWall, ...sideWalls, ...(bench ? [benchArea] : [meetingTable, ...meetingChairs]), sofa, coffeeTable, kitchenette, equipmentCabinet, taskBoard, catWater,
    ...floorPlants.map(({ x, z, scale }) => ({ x, z, width: 1.10 * scale, depth: 1.05 * scale })),
  ];
  for (let i = 0; i < desks; i++) obstacles.push(deskFootprint(i));
  if (desks <= 6) obstacles.push(draftingTable, ...draftingStools);
  if (desks <= 3) obstacles.push(...readingChairs, readingTable);
  return obstacles;
}

export function hasClearance(x: number, z: number, obstacles: readonly WalkObstacle[], radius: number) {
  return !obstacles.some((item) => Math.abs(x - item.x) < item.width / 2 + radius
    && Math.abs(z - item.z) < item.depth / 2 + radius);
}

export function insideFloor(x: number, z: number, radius: number) {
  return Math.abs(x) <= FLOOR_W / 2 - radius && Math.abs(z) <= FLOOR_D / 2 - radius;
}
