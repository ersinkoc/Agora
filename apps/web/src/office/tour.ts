import { CAMPUS_DESKS, shownBuildings, shownDesks, shownFloors } from './directory';
import type { OfficeBuilding, OfficeSelection } from './model';

export const TOUR_MAX_STOPS = 8;

export type TourReason = 'needs-you' | 'working' | 'building';

export interface TourStop {
  location: OfficeSelection;
  machineName: string;
  floorName?: string;
  agentName?: string;
  reason: TourReason;
}

export interface TourPlan {
  stops: TourStop[];
  /** Active stops beyond `TOUR_MAX_STOPS` (shown in caption as "N more in Places"). */
  moreInPlaces: number;
}

/**
 * Orders camera stops for the Office Tour from what is drawn on the map (`shownBuildings` / `shownFloors` / `shownDesks`):
 * 1. Agents waiting on user input (`needs-you`),
 * 2. Agents actively `working`,
 * 3. Online buildings (or all drawn buildings if none are online) when nothing is active.
 * Caps at `TOUR_MAX_STOPS` (8) so a full tour finishes in under ~30 s.
 */
export function planTour(buildings: readonly OfficeBuilding[]): TourPlan {
  const needsYou: TourStop[] = [];
  const working: TourStop[] = [];
  const onlineBuildings: TourStop[] = [];
  const drawnBuildings = shownBuildings(buildings);

  for (const building of drawnBuildings) {
    if (!building.online) continue;
    onlineBuildings.push({
      location: { machine: building.id },
      machineName: building.name,
      reason: 'building',
    });
    for (const floor of shownFloors(building)) {
      for (const agent of shownDesks(building, floor, CAMPUS_DESKS)) {
        if (agent.state === 'needs-you') {
          needsYou.push({
            location: { machine: building.id, floor: floor.id, agent: agent.id },
            machineName: building.name,
            floorName: floor.name,
            agentName: agent.name,
            reason: 'needs-you',
          });
        } else if (agent.state === 'working') {
          working.push({
            location: { machine: building.id, floor: floor.id, agent: agent.id },
            machineName: building.name,
            floorName: floor.name,
            agentName: agent.name,
            reason: 'working',
          });
        }
      }
    }
  }

  const active = [...needsYou, ...working];
  if (active.length > 0) {
    return {
      stops: active.slice(0, TOUR_MAX_STOPS),
      moreInPlaces: Math.max(0, active.length - TOUR_MAX_STOPS),
    };
  }
  if (onlineBuildings.length > 0) {
    return {
      stops: onlineBuildings.slice(0, TOUR_MAX_STOPS),
      moreInPlaces: Math.max(0, onlineBuildings.length - TOUR_MAX_STOPS),
    };
  }
  return {
    stops: drawnBuildings.slice(0, TOUR_MAX_STOPS).map((building) => ({
      location: { machine: building.id },
      machineName: building.name,
      reason: 'building' as const,
    })),
    moreInPlaces: Math.max(0, drawnBuildings.length - TOUR_MAX_STOPS),
  };
}
