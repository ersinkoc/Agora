import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { CAT_RADIUS } from './cat';
import { CrowdBody, CrowdSurface, arrangeCrowd } from './crowd';
import { AGENT_RADIUS, BASE_FLOOR_Y, FLOOR_D, FLOOR_W, floorObstacles, hasClearance } from './floorPlan';
import { gardenRoutes } from './garden';
import { OfficeScene } from './scene';

const seconds = 1 / 30;

describe('passing in the 3D Office', () => {
  it('lets two agents pass in both directions through the central aisle', () => {
    const obstacles = floorObstacles(9);
    const aisle = new CrowdSurface(new Vector3(), FLOOR_W / 2, FLOOR_D / 2, obstacles);
    const south = new CrowdBody(0.40, AGENT_RADIUS);
    const north = new CrowdBody(0.40, AGENT_RADIUS);
    north.surface = south.surface = aisle;
    for (let frame = 0; frame <= 60; frame++) {
      const z = -1.65 + 3.40 * frame / 60;
      north.anchor.set(1.54, 0, -z);
      south.anchor.set(1.54, 0, z);
      arrangeCrowd([south, north], seconds);
      for (const body of [south, north]) {
        expect(hasClearance(body.position.x, body.position.z, obstacles, AGENT_RADIUS)).toBe(true);
      }
      expect(south.position.distanceTo(north.position)).toBeGreaterThan(0.87);
    }
    expect(south.position.z).toBeGreaterThan(north.position.z);
    expect(south.position.x).toBeCloseTo(south.anchor.x, 1);
  });

  it('has a cat give way to a stationary agent and ease back to its route', () => {
    const aisle = new CrowdSurface(new Vector3(), 3, 5, []);
    const cat = new CrowdBody(0.39, CAT_RADIUS, 3);
    const agent = new CrowdBody(0.40, AGENT_RADIUS);
    cat.surface = aisle;
    cat.anchor.set(0, 0.095, 0.55);
    arrangeCrowd([cat, agent], seconds);
    expect(agent.position).toEqual(agent.anchor);
    expect(cat.position.z).toBeCloseTo(0.87);
    for (let frame = 1; frame <= 38; frame++) {
      cat.anchor.z = 0.55 + frame / 30;
      arrangeCrowd([cat, agent], seconds);
    }
    expect(cat.position.z).toBeCloseTo(cat.anchor.z, 1);
  });

  it('sidesteps with more space for the cat and respects separate floor heights', () => {
    const aisle = new CrowdSurface(new Vector3(), 3, 5, []);
    const cat = new CrowdBody(0.39, CAT_RADIUS, 3);
    const agent = new CrowdBody(0.40, AGENT_RADIUS);
    cat.surface = agent.surface = aisle;
    cat.anchor.z = -0.22;
    agent.anchor.z = 0.22;
    arrangeCrowd([cat, agent], seconds);
    expect(cat.position.distanceTo(cat.anchor)).toBeGreaterThan(agent.position.distanceTo(agent.anchor));
    cat.anchor.y = 3.65;
    for (let i = 0; i < 45; i++) arrangeCrowd([cat, agent], seconds);
    expect(cat.position.distanceTo(cat.anchor)).toBeLessThan(0.001);
    expect(agent.position.distanceTo(agent.anchor)).toBeLessThan(0.001);
  });

  it('keeps an attempted sidestep on the deck and out of a planter', () => {
    const deck = new CrowdSurface(new Vector3(), 2.6, 1.56, [{ x: 0, z: 0, width: 2, depth: 0.77 }], 0.21);
    const lead = new CrowdBody(0.4, AGENT_RADIUS);
    const other = new CrowdBody(0.4, AGENT_RADIUS);
    lead.anchor.set(0, 0, 1.1);
    other.anchor.set(0, 0, 1.2);
    lead.surface = other.surface = deck;
    arrangeCrowd([lead, other], seconds);
    expect(lead.position.z).toBeGreaterThan(0.77 / 2 + AGENT_RADIUS);
    expect(other.position.z).toBeLessThanOrEqual(1.56 - 0.21);
  });
});

describe('board visits in a shared office', () => {
  it('lets the oldest waiting delivery visit first and releases the floor on return', () => {
    const floor = new Vector3(0, BASE_FLOOR_Y, 0);
    const board = new Vector3(3.4, floor.y, -3.55);
    const makeFigure = (seat: number, title: string, queuedAt: number, floorBoard = board) => {
      const gardens = gardenRoutes(floor, new Vector3(), 3, seat);
      return {
        home: gardens.commute.points[0]!, gardens, board: floorBoard,
        agent: { id: title, name: title, state: 'working' }, live: true,
        trip: { commute: 0, loop: 0 }, lift: { walkers: [] },
        crowd: new CrowdBody(0.40, AGENT_RADIUS), boardWalkSeconds: gardens.board.length / 2.75,
        visitSeconds: undefined as number | undefined, task: undefined as string | undefined,
        pendingVisit: { title, queuedAt } as { title: string; queuedAt: number } | undefined,
      };
    };
    const recent = makeFigure(0, 'Recent delivery', 20);
    const older = makeFigure(1, 'Earlier delivery', 10);
    const otherFloor = makeFigure(2, 'Another floor', 20, board.clone());
    type FixtureFigure = ReturnType<typeof makeFigure>;
    const scene = Object.assign(Object.create(OfficeScene.prototype), {
      figures: new Map([['recent', recent], ['older', older], ['another', otherFloor]]),
      activeBoards: new Set(), nextBoardVisitors: new Map(),
    }) as { prepareRoutes(seconds: number): void; advanceFigure(figure: FixtureFigure, seconds: number, moving: boolean): void };
    const step = (elapsed: number) => {
      scene.prepareRoutes(elapsed);
      for (const figure of [recent, older, otherFloor]) scene.advanceFigure(figure, elapsed, true);
    };
    step(0);
    expect(older.task).toBe('Earlier delivery');
    expect(otherFloor.task).toBe('Another floor');
    expect(recent.pendingVisit?.title).toBe('Recent delivery');
    step(older.boardWalkSeconds + 0.3);
    expect(recent.visitSeconds).toBeUndefined();
    step(older.boardWalkSeconds + 1.8);
    expect(recent.task).toBe('Recent delivery');
    expect(older.visitSeconds).toBeUndefined();
  });
});
