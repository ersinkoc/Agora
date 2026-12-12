import { Color, InstancedMesh, Matrix4, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CAT_RADIUS, CAT_SHADOW_OFFSET, CatPatrol, catPath, catSeatAtDesk, catSeatNear, circuitDistanceNear, courtyardCatRoute, officeCat, officeCatRoute } from './cat';
import { pavilionFurniture, pavilionFront } from './campusPlan';
import { BASE_FLOOR_Y, catCushion, floorObstacles, hasClearance, insideFloor, type WalkObstacle } from './floorPlan';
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
    // t-6313 step 9: a full floor's hot-desk bench is one box the cat goes around.
    const route = officeCatRoute(floor, 9, true);
    expect(route).toBeDefined();
    for (const point of checkRoute(route!, floor, floorObstacles(9, true))) expect(insideFloor(point.x, point.z, CAT_RADIUS)).toBe(true);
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

  it('casts no shadow-map shadow: its contact shadow lies under it, away from the sun, whichever way it walks (t-6425)', () => {
    const route = officeCatRoute(new Vector3(), 9)!;
    const b = new Blocks();
    const color = new Color('#917e85');
    const palette = { suit: [color, color], wood: color, ink: color, porcelain: color, accent: color, shadow: color } as Palette;
    const cat = officeCat(b, palette, route, new CatPatrol(route));
    const [shadow, body] = cat.model.children as InstancedMesh[];
    expect(body!.castShadow).toBe(false);
    expect(body!.receiveShadow).toBe(true);
    expect(shadow!.castShadow).toBe(false);
    const matrix = new Matrix4();
    const under = new Vector3();
    const centre = new Vector3();
    const position = new Vector3();
    const headings = new Set<number>();
    for (let frame = 0; frame < 24; frame++) {
      cat.patrol.advance(route.duration / 24, position);
      cat.draw(position);
      cat.model.updateMatrixWorld(true);
      headings.add(Math.round(cat.model.rotation.y * 10));
      shadow!.getMatrixAt(0, matrix);
      under.setFromMatrixPosition(matrix.premultiply(shadow!.matrixWorld));
      centre.set(0, 0, 0.02).applyMatrix4(cat.model.matrixWorld);
      expect(under.x - centre.x).toBeCloseTo(CAT_SHADOW_OFFSET.x, 3);
      expect(under.z - centre.z).toBeCloseTo(CAT_SHADOW_OFFSET.z, 3);
      expect(under.y - position.y).toBeGreaterThan(0);
      expect(under.y - position.y).toBeLessThan(0.01);
    }
    expect(headings.size).toBeGreaterThan(3);
    b.dispose();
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

describe('the cat and the agent who needs you (t-6313 step 5b)', () => {
  const floor = new Vector3(12, BASE_FLOOR_Y, 27);
  const at = new Vector3();
  const next = new Vector3();
  const back = new Vector3();
  const walk = (patrol: CatPatrol, seconds: number) => {
    for (let frame = 0; frame < seconds * 30; frame++) patrol.advance(1 / 30, at, false);
  };

  it('has a seat it can reach beside every desk, clear of the furniture, and far enough from the agent not to push it', () => {
    for (let desks = 1; desks <= 9; desks++) {
      const route = officeCatRoute(floor, desks)!;
      for (let index = 0; index < desks; index++) {
        const seat = catSeatAtDesk(route, index);
        expect(seat, `${desks} desks, desk ${index}`).toBeDefined();
        const { spot, face } = seat!;
        expect(hasClearance(spot.x - floor.x, spot.z - floor.z, floorObstacles(desks), CAT_RADIUS)).toBe(true);
        expect(insideFloor(spot.x - floor.x, spot.z - floor.z, CAT_RADIUS)).toBe(true);
        const gap = Math.hypot(spot.x - face.x, spot.z - face.z);
        // The crowd keeps a cat (0.39) and an agent (0.40) 0.87 apart; nearer, it would nudge them every frame.
        expect(gap).toBeGreaterThan(0.87);
        expect(gap).toBeLessThan(1.1);
      }
    }
  });

  it('walks to the seat, waits there turned to the agent, then walks back and goes on with its round', () => {
    const route = officeCatRoute(floor, 9)!;
    const patrol = new CatPatrol(route, 0);
    patrol.advance(1, at);
    const { spot, face } = catSeatAtDesk(route, 4)!;
    patrol.call('agent-a', catPath(route, at, spot)!, face);
    expect(patrol.called).toBe('agent-a');
    expect(patrol.stopped).toBe(false);
    walk(patrol, 30);
    expect(at.distanceTo(spot)).toBeLessThan(1e-6);
    expect(patrol.calledTo('agent-a', spot)).toBe(true);
    expect(patrol.settling).toBe(1);
    expect(patrol.asleep).toBe(false);
    // Turned to the agent: its nose (local -z) points from the seat to the agent.
    const heading = patrol.heading(next, back)!;
    const nose = new Vector3(0, 0, -1).applyAxisAngle(new Vector3(0, 1, 0), heading);
    const toAgent = face.clone().sub(spot).setY(0).normalize();
    expect(nose.dot(toAgent)).toBeGreaterThan(0.999);
    // It stays put while it waits, even with the office quiet.
    const seated = at.clone();
    for (let frame = 0; frame < 30 * 20; frame++) patrol.advance(1 / 30, at, true);
    expect(at).toEqual(seated);

    const resume = circuitDistanceNear(route, at);
    const onCircuit = placeOnRoute(route, resume, new Vector3());
    patrol.release(catPath(route, at, onCircuit)!, resume);
    expect(patrol.called).toBeUndefined();
    walk(patrol, 10);
    expect(patrol.trip).toBeUndefined();
    // Back on its round: a few seconds on, it is still on the circuit.
    walk(patrol, 3);
    const offCircuit = Math.min(...Array.from({ length: Math.ceil(route.length * 20) }, (_, i) =>
      placeOnRoute(route, i / 20, new Vector3()).distanceTo(at)));
    expect(offCircuit).toBeLessThan(0.06);
  });

  it('is at the seat at once under reduced motion, and back on its round at once after', () => {
    const route = officeCatRoute(floor, 9)!;
    const patrol = new CatPatrol(route, 0);
    patrol.advance(0, at);
    const { spot, face } = catSeatAtDesk(route, 0)!;
    patrol.call('agent-a', catPath(route, at, spot)!, face, true);
    patrol.advance(0, at);
    expect(at.distanceTo(spot)).toBeLessThan(1e-6);
    expect(patrol.settling).toBe(1);
    const resume = circuitDistanceNear(route, at);
    patrol.release(catPath(route, at, placeOnRoute(route, resume, new Vector3()))!, resume, true);
    patrol.advance(0, at);
    expect(patrol.trip).toBeUndefined();
    expect(at.distanceTo(placeOnRoute(route, resume, new Vector3()))).toBeLessThan(1e-6);
  });

  it('keeps its walk across a rebuild of the same place', () => {
    const route = officeCatRoute(floor, 9)!;
    const patrol = new CatPatrol(route, 0);
    patrol.advance(0, at);
    const { spot, face } = catSeatAtDesk(route, 8)!;
    patrol.call('agent-a', catPath(route, at, spot)!, face);
    walk(patrol, 1);
    const halfway = at.clone();
    const rebuilt = new CatPatrol(route, patrol.time, patrol.animationTime, patrol.trip);
    rebuilt.advance(0, at);
    expect(at.distanceTo(halfway)).toBeLessThan(1e-6);
    expect(rebuilt.called).toBe('agent-a');
  });

  it('waits on the forecourt at the point of its circuit nearest the building', () => {
    const hub = new Vector3(0, 0, 0);
    const route = courtyardCatRoute(hub)!;
    const building = new Vector3(30, 0, 10);
    const { spot, face } = catSeatNear(route, building);
    for (let distance = 0; distance < route.length; distance += 0.25) {
      const point = placeOnRoute(route, distance, new Vector3());
      expect(Math.hypot(point.x - building.x, point.z - building.z)).toBeGreaterThanOrEqual(Math.hypot(spot.x - building.x, spot.z - building.z) - 0.05);
    }
    expect(face.x).toBe(building.x);
    expect(face.z).toBe(building.z);
  });
});
