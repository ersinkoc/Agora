import { fuzzyScore, rank } from '../fuzzy';
import type { UiState } from '../model';
import { onBreak, type OfficeBuilding, type OfficeSelection } from './model';

export type OfficeFilter = 'waiting' | 'garden';

export interface OfficePlace {
  location: OfficeSelection;
  kind: 'machine' | 'floor' | 'agent';
  name: string;
  machine: string;
  floor?: string;
  state?: UiState;
  break?: boolean;
}

export function officePlaces(buildings: readonly OfficeBuilding[]): OfficePlace[] {
  const places: OfficePlace[] = [];
  for (const building of buildings) {
    const machine = building.id;
    places.push({ kind: 'machine', name: building.name, machine: building.name, location: { machine } });
    for (const floor of building.floors) {
      const area = { machine: building.name, floor: floor.name };
      places.push({ ...area, kind: 'floor', name: floor.name, location: { machine, floor: floor.id } });
      for (const agent of floor.agents) {
        places.push({ ...area, kind: 'agent', name: agent.name, location: { machine, floor: floor.id, agent: agent.id },
          state: building.online ? agent.state : 'unknown', break: onBreak(agent, building.online) });
      }
    }
  }
  return places;
}

export function findPlaces(places: readonly OfficePlace[], query: string, filter?: OfficeFilter): OfficePlace[] {
  const candidates = filter ? places.filter((place) => filter === 'waiting' ? place.state === 'needs-you' : place.break) : places;
  const [first, ...rest] = query.trim().split(/\s+/);
  const text = (place: OfficePlace) => [place.name, place.floor, place.machine].filter(Boolean).join(' ');
  return rank(candidates.filter((place) => rest.every((word) => fuzzyScore(word, text(place)) !== null)), first ?? '', text);
}

/** Keep pinned routes visible even when the ordinary campus or floor limit was reached. */
export function includePlaces<T>(entries: readonly T[], max: number, pinned: (entry: T) => boolean): T[] {
  const shown = entries.slice(0, max);
  for (const entry of entries.slice(max)) {
    if (!pinned(entry)) continue;
    let slot = shown.length - 1;
    while (slot >= 0 && pinned(shown[slot]!)) slot--;
    if (slot !== -1) shown[slot] = entry;
  }
  return shown;
}
