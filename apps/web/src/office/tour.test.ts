import { describe, expect, it } from 'vitest';
import type { OfficeBuilding } from './model';
import { planTour, TOUR_MAX_STOPS } from './tour';

function makeBuilding(id: string, online: boolean, states: Array<'working' | 'needs-you' | 'idle' | 'finished'>): OfficeBuilding {
  return {
    id,
    name: id,
    online,
    floors: [{
      id: `${id}-f1`,
      name: 'proj',
      agents: states.map((state, i) => ({
        id: `${id}-a${i}`,
        name: `agent-${i}`,
        state,
      })),
      tasks: [],
    }],
  };
}

describe('Office tour stop planning', () => {
  it('visits needs-you agents before working agents and skips idle/offline', () => {
    const plan = planTour([
      makeBuilding('laptop', true, ['idle', 'working']),
      makeBuilding('offline', false, ['needs-you']),
      makeBuilding('studio', true, ['needs-you', 'finished']),
    ]);
    expect(plan.moreInPlaces).toBe(0);
    expect(plan.stops.map((s) => `${s.machineName}:${s.agentName}:${s.reason}`)).toEqual([
      'studio:agent-0:needs-you',
      'laptop:agent-1:working',
    ]);
  });

  it('caps at 8 stops and reports remaining active stops as moreInPlaces', () => {
    const buildings = Array.from({ length: 6 }, (_, i) =>
      makeBuilding(`m-${i}`, true, ['working', 'working']));
    const plan = planTour(buildings);
    expect(plan.stops).toHaveLength(TOUR_MAX_STOPS);
    expect(plan.moreInPlaces).toBe(4);
  });

  it('only includes agents drawn on the map (respects CAMPUS_DESKS / shownBuildings)', () => {
    const plan = planTour([
      makeBuilding('studio', true, ['idle', 'idle', 'idle', 'working']),
    ]);
    // 4th idle/working agent is beyond CAMPUS_DESKS=3 and not pinned (only needs-you is pinned), so tour falls back to the building.
    expect(plan.stops.map((s) => `${s.machineName}:${s.reason}`)).toEqual(['studio:building']);
  });

  it('falls back to online buildings when nothing needs you or works', () => {
    const plan = planTour([
      makeBuilding('laptop', true, ['idle']),
      makeBuilding('offline', false, ['idle']),
      makeBuilding('studio', true, ['finished']),
    ]);
    expect(plan.stops.map((s) => `${s.machineName}:${s.reason}`)).toEqual([
      'laptop:building',
      'studio:building',
    ]);
  });
});
