import { describe, expect, it } from 'vitest';
import { CAMPUS_DESKS, CAMPUS_LIMIT, DESK_LIMIT, FLOOR_LIMIT, findPlaces, includePlaces, officePlaces, shownBuildings, shownDesks, shownFloors } from './directory';
import type { OfficeAgent, OfficeFloor } from './model';
import type { OfficeBuilding } from './model';

const buildings: OfficeBuilding[] = [{
  id: 'm1', name: 'Laptop', online: true,
  floors: [{ id: 'p', name: 'Compiler', tasks: [], agents: [
    { id: 'm1/a', name: 'Codex · dusk', state: 'working' },
    { id: 'm1/b', name: 'Codex · mint', state: 'needs-you' },
  ] }],
}, {
  id: 'm2', name: 'Desktop', online: false,
  floors: [{ id: 'p', name: 'Compiler', tasks: [], agents: [{ id: 'm2/a', name: 'Codex · mint', state: 'needs-you' }] }],
}];

describe('the office directory', () => {
  const places = officePlaces(buildings);

  it('finds a desk using its machine, project and name without mixing identical labels', () => {
    expect(findPlaces(places, 'desktop compiler mint').map((place) => place.location)).toEqual([
      { machine: 'm2', floor: 'p', agent: 'm2/a' },
    ]);
    expect(findPlaces(places, 'compiler').filter((place) => place.kind === 'floor')).toHaveLength(2);
  });

  it('offers only online waiting agents in the needs-you view', () => {
    expect(findPlaces(places, 'mint', 'waiting').map((place) => place.location.agent)).toEqual(['m1/b']);
    expect(findPlaces(places, 'desktop', 'waiting')).toEqual([]);
  });

  it('reserves room for both route endpoints without expanding the render budget, in the entries\' own order', () => {
    const desks = ['a', 'b', 'c', 'd', 'e'];
    expect(includePlaces(desks, 3, (id) => id === 'd' || id === 'e')).toEqual(['a', 'd', 'e']);
    expect(desks).toEqual(['a', 'b', 'c', 'd', 'e']);
    // Within the limit nothing is dropped; past it the lowest rank goes first, and more pinned than room keeps the first pinned.
    expect(includePlaces(desks, 5, () => false)).toEqual(desks);
    expect(includePlaces(desks, 3, () => false, (id) => (id === 'a' || id === 'b' ? 1 : 0))).toEqual(['c', 'd', 'e']);
    expect(includePlaces(desks, 2, () => true)).toEqual(['a', 'b']);
  });
});

// t-6313 O1: a fleet past every limit, its one agent that needs you named to sort last (as the scale fixture did).
const agent = (id: string, state: OfficeAgent['state'] = 'working'): OfficeAgent => ({ id, name: id, state });
const floorOf = (id: string, agents: OfficeAgent[]): OfficeFloor => ({ id, name: id, tasks: [], agents });
const host = (id: string, online: boolean, floors: OfficeFloor[]): OfficeBuilding => ({ id, name: id, online, floors });

describe('what the office shows past its limits', () => {
  it('draws the desk of an agent that needs you past the 9th, and keeps every other desk where it was', () => {
    const agents = Array.from({ length: 30 }, (_, i) => agent(`m/a${String(i).padStart(2, '0')}`, i === 29 ? 'needs-you' : 'working'));
    const machine = host('m', true, [floorOf('p', agents)]);
    const shown = shownDesks(machine, machine.floors[0]!, DESK_LIMIT).map((entry) => entry.id);
    expect(shown).toHaveLength(DESK_LIMIT);
    expect(shown.slice(0, DESK_LIMIT - 1)).toEqual(agents.slice(0, DESK_LIMIT - 1).map((entry) => entry.id));
    expect(shown.at(-1)).toBe('m/a29');
    // On the campus a floor draws three desks, the waiting one among them; the one chosen is pinned too.
    expect(shownDesks(machine, machine.floors[0]!, CAMPUS_DESKS).map((entry) => entry.id)).toEqual(['m/a00', 'm/a01', 'm/a29']);
    expect(shownDesks(machine, machine.floors[0]!, CAMPUS_DESKS, { selection: { machine: 'm', floor: 'p', agent: 'm/a20' } })
      .map((entry) => entry.id)).toEqual(['m/a00', 'm/a20', 'm/a29']);
    // An offline machine's agents read as unknown: nothing of it is pinned as waiting.
    const offline = host('m', false, machine.floors);
    expect(shownDesks(offline, offline.floors[0]!, DESK_LIMIT).map((entry) => entry.id)).toEqual(agents.slice(0, DESK_LIMIT).map((entry) => entry.id));
  });

  it('draws the floor that holds an agent who needs you past the 4th, and the chosen floor alone', () => {
    const floors = ['a', 'b', 'c', 'd', 'e'].map((id) => floorOf(id, [agent(`m/${id}`, id === 'e' ? 'needs-you' : 'idle')]));
    const machine = host('m', true, floors);
    expect(shownFloors(machine).map((floor) => floor.id)).toEqual(['a', 'b', 'c', 'e']);
    expect(shownFloors(machine).length).toBe(FLOOR_LIMIT);
    expect(shownFloors(machine, { selection: { machine: 'm', floor: 'd' } }).map((floor) => floor.id)).toEqual(['d']);
    // A route's end is pinned the same way.
    const quiet = host('m', true, floors.map((floor) => ({ ...floor, agents: floor.agents.map((entry) => ({ ...entry, state: 'idle' as const })) })));
    expect(shownFloors(quiet, { route: { key: 'k', from: 'm/e', to: 'm/a', kind: 'message' } }).map((floor) => floor.id)).toEqual(['a', 'b', 'c', 'e']);
  });

  it('gives the campus\'s lots to online machines first, and to one holding an agent who needs you before any', () => {
    const names = Array.from({ length: 13 }, (_, i) => `h${String(i).padStart(2, '0')}`);
    // h10 and h11 are offline; h12, past the limit by name, is online and holds the agent who needs you.
    const fleet = names.map((id, i) => host(id, i !== 10 && i !== 11, [floorOf('p', [agent(`${id}/a`, i === 12 ? 'needs-you' : 'working')])]));
    const shown = shownBuildings(fleet).map((building) => building.id);
    expect(shown).toHaveLength(CAMPUS_LIMIT);
    expect(shown).toContain('h12');
    expect(shown).not.toContain('h11');
    expect(shown).toContain('h10');
    // With nobody waiting, an offline machine still never takes an online one's lot.
    const calm = fleet.map((building) => ({ ...building, floors: building.floors.map((floor) => ({ ...floor,
      agents: floor.agents.map((entry) => ({ ...entry, state: 'working' as const })) })) }));
    // Twelve lots, eleven online machines and the first offline one by name; shown in name order.
    expect(shownBuildings(calm).map((building) => building.id)).toEqual(names.filter((id) => id !== 'h11'));
    // The machine chosen (in Places, say) is pinned too, whatever its place by name or state.
    expect(shownBuildings(calm, { selection: { machine: 'h11' } }).map((building) => building.id)).toContain('h11');
    // A waiting agent on an offline machine reads as unknown and pins nothing.
    const away = fleet.map((building) => (building.id === 'h12' ? { ...building, online: false } : building));
    expect(shownBuildings(away).map((building) => building.id)).not.toContain('h12');
  });
});
