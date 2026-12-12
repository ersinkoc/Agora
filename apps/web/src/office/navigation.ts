import type { Vector3 } from 'three';
import { floorObstacles, hasClearance, insideFloor, type FloorPoint, type WalkObstacle } from './floorPlan';

const CORNER_GAP = 0.01;

function intersects(from: FloorPoint, to: FloorPoint, obstacle: WalkObstacle, radius: number) {
  const x = from.x - obstacle.x;
  const z = from.z - obstacle.z;
  const dx = to.x - from.x;
  const dz = to.z - from.z;
  const halfW = obstacle.width / 2 + radius;
  const halfD = obstacle.depth / 2 + radius;
  if ((dx === 0 && Math.abs(x) >= halfW) || (dz === 0 && Math.abs(z) >= halfD)) return false;
  const tx = dx ? (-halfW - x) / dx : -Infinity;
  const sx = dx ? (halfW - x) / dx : Infinity;
  const tz = dz ? (-halfD - z) / dz : -Infinity;
  const sz = dz ? (halfD - z) / dz : Infinity;
  return Math.max(0, Math.min(tx, sx), Math.min(tz, sz)) < Math.min(1, Math.max(tx, sx), Math.max(tz, sz));
}

export function clearSegment(from: FloorPoint, to: FloorPoint, obstacles: readonly WalkObstacle[], radius: number) {
  for (const obstacle of obstacles) {
    if (intersects(from, to, obstacle, radius)) return false;
  }
  return true;
}

function distance(from: FloorPoint, to: FloorPoint) {
  return Math.hypot(to.x - from.x, to.z - from.z);
}

/** Shortest paths around furniture, via visible corners of its buffered footprint. All work happens on layout changes. */
export function navigation(obstacles: readonly WalkObstacle[], radius: number, inside: (x: number, z: number) => boolean) {
  const open = ({ x, z }: FloorPoint) => inside(x, z) && hasClearance(x, z, obstacles, radius);
  const corners = obstacles.flatMap(({ x, z, width, depth }) => [-1, 1].flatMap((side) =>
    [-1, 1].map((end) => ({
      x: x + side * (width / 2 + radius + CORNER_GAP),
      z: z + end * (depth / 2 + radius + CORNER_GAP),
    })))).filter(open);
  const visible = (from: FloorPoint, to: FloorPoint) =>
    clearSegment(from, to, obstacles, radius) ? distance(from, to) : Infinity;
  const edges = corners.map((from) => corners.map((to) => visible(from, to)));

  return (from: FloorPoint, to: FloorPoint): FloorPoint[] | undefined => {
    if (!open(from) || !open(to)) return undefined;
    if (Number.isFinite(visible(from, to))) return [from, to];
    const distances = corners.map((corner) => visible(from, corner));
    const ends = corners.map((corner) => visible(corner, to));
    const previous = corners.map(() => -1);
    const visited = new Set<number>();
    let best = Infinity;
    let last = -1;
    for (let step = 0; step < corners.length; step++) {
      let next = -1;
      let shortest = best;
      for (let i = 0; i < corners.length; i++) {
        if (!visited.has(i) && distances[i]! < shortest) {
          shortest = distances[i]!;
          next = i;
        }
      }
      if (next === -1) break;
      visited.add(next);
      if (shortest + ends[next]! < best) {
        best = shortest + ends[next]!;
        last = next;
      }
      for (let i = 0; i < corners.length; i++) {
        const via = shortest + edges[next]![i]!;
        if (via < distances[i]!) {
          distances[i] = via;
          previous[i] = next;
        }
      }
    }
    if (last === -1) return undefined;
    const points = [to];
    for (let i = last; i !== -1; i = previous[i]!) points.push(corners[i]!);
    points.push(from);
    return points.reverse();
  };
}

export type FindRoute = ReturnType<typeof navigation>;
const floorRoutes = new Map<string, Map<number, FindRoute>>();

/** `bench`: the floor's meeting corner is a hot-desk bench (t-6313 step 9), one box to walk around. */
export function floorNavigation(desks: number, radius: number, bench = false) {
  const key = `${desks}:${bench}`;
  let byRadius = floorRoutes.get(key);
  if (!byRadius) floorRoutes.set(key, byRadius = new Map());
  let route = byRadius.get(radius);
  if (!route) {
    route = navigation(floorObstacles(desks, bench), radius, (x, z) => insideFloor(x, z, radius));
    byRadius.set(radius, route);
  }
  return route;
}

export interface MeasuredRoute { points: Vector3[]; ends: number[]; length: number }

export function measureRoute(points: Vector3[]): MeasuredRoute {
  let total = 0;
  const ends = points.slice(1).map((point, index) => (total += point.distanceTo(points[index]!)));
  return { points, ends, length: total };
}

export function placeOnRoute(route: MeasuredRoute, distance: number, out: Vector3) {
  if (distance <= 0) return out.copy(route.points[0]!);
  if (distance >= route.length) return out.copy(route.points[route.points.length - 1]!);
  let segment = 0;
  while (route.ends[segment]! < distance) segment++;
  const from = route.points[segment]!;
  const to = route.points[segment + 1]!;
  const begin = route.ends[segment - 1] ?? 0;
  const length = route.ends[segment]! - begin;
  return out.lerpVectors(from, to, length ? (distance - begin) / length : 0);
}
