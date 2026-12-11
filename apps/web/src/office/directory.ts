import { fuzzyScore, rank } from '../fuzzy';
import type { UiState } from '../model';
import { onBreak, type OfficeActivity, type OfficeAgent, type OfficeBuilding, type OfficeFloor, type OfficeSelection } from './model';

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

/** Machines on the campus, projects (floors) in a building, and desks on a floor the scene draws at most. */
export const CAMPUS_LIMIT = 12;
export const FLOOR_LIMIT = 4;
export const DESK_LIMIT = 9;
/** On the campus, a floor of a building that is not open draws this many desks. */
export const CAMPUS_DESKS = 3;

/** What a limited place shows (t-6313 O1): every pinned entry, then the others by `rank` (lower first; the entries' own order within a
 *  rank), at most `max`. Returned in the entries' own order, so a place shown keeps its slot while something else comes or goes. */
export function includePlaces<T>(entries: readonly T[], max: number, pinned: (entry: T) => boolean, rank: (entry: T) => number = () => 0): T[] {
  if (entries.length <= max) return [...entries];
  const kept = new Set(entries.map((entry, index) => ({ index, key: pinned(entry) ? -1 : rank(entry) }))
    .sort((a, b) => a.key - b.key || a.index - b.index).slice(0, max).map(({ index }) => index));
  return entries.filter((_, index) => kept.has(index));
}

/** What the scene and its tags pin past a limit: the one chosen, both ends of a traced route, and every agent that needs you. */
export interface ShownFocus { selection?: OfficeSelection; route?: OfficeActivity }

const waiting = (agent: OfficeAgent, online: boolean) => online && agent.state === 'needs-you';
const routeEnd = (agent: OfficeAgent, route?: OfficeActivity) => !!route && (agent.id === route.from || agent.id === route.to);

/** The campus's machines: pinned ones (the one chosen, a route's ends, one that holds an agent who needs you), then online before
 *  offline. (Choosing a machine opens its building, which the scene then draws alone; the pin keeps the list right wherever it is read.) */
export function shownBuildings(buildings: readonly OfficeBuilding[], { selection, route }: ShownFocus = {}): OfficeBuilding[] {
  return includePlaces(buildings, CAMPUS_LIMIT,
    (building) => building.id === selection?.machine || building.id === route?.fromMachine || building.id === route?.toMachine
      || building.floors.some((floor) => floor.agents.some((agent) => waiting(agent, building.online))),
    (building) => (building.online ? 0 : 1));
}

/** A building's floors: the one chosen alone, else those holding a route's end or an agent who needs you, then the others. */
export function shownFloors(building: OfficeBuilding, { selection, route }: ShownFocus = {}): OfficeFloor[] {
  const chosen = building.floors.find((floor) => floor.id === selection?.floor);
  if (chosen) return [chosen];
  return includePlaces(building.floors, FLOOR_LIMIT,
    (floor) => floor.agents.some((agent) => routeEnd(agent, route) || waiting(agent, building.online)));
}

/** A floor's desks (`max`: DESK_LIMIT in an open building, CAMPUS_DESKS on the campus): the agent chosen, a route's ends and every
 *  agent who needs you, then the others. */
export function shownDesks(building: OfficeBuilding, floor: OfficeFloor, max: number, { selection, route }: ShownFocus = {}): OfficeAgent[] {
  return includePlaces(floor.agents, max,
    (agent) => agent.id === selection?.agent || routeEnd(agent, route) || waiting(agent, building.online));
}
