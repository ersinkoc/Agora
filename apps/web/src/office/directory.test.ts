import { describe, expect, it } from 'vitest';
import { findPlaces, includePlaces, officePlaces } from './directory';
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
    expect(findPlaces(places, 'desktop compiler mint', false).map((place) => place.location)).toEqual([
      { machine: 'm2', floor: 'p', agent: 'm2/a' },
    ]);
    expect(findPlaces(places, 'compiler', false).filter((place) => place.kind === 'floor')).toHaveLength(2);
  });

  it('offers only online waiting agents in the needs-you view', () => {
    expect(findPlaces(places, 'mint', true).map((place) => place.location.agent)).toEqual(['m1/b']);
    expect(findPlaces(places, 'desktop', true)).toEqual([]);
  });

  it('reserves room for both route endpoints without expanding the render budget', () => {
    const desks = ['a', 'b', 'c', 'd', 'e'];
    expect(includePlaces(desks, 3, (id) => id === 'd' || id === 'e')).toEqual(['a', 'e', 'd']);
    expect(desks).toEqual(['a', 'b', 'c', 'd', 'e']);
  });
});
