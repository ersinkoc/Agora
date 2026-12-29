import { describe, expect, it } from 'vitest';
import { addressOfPlace, placeOfAddress } from './placeAddress';
import { isMachinesHash, machineOfHash, machinePartOfHash } from './paletteExtras';
import { machineItem, machinesFleetHash } from '../shell/machineItem';

describe('Machines fleet pages keep machine names in their published namespace', () => {
  it.each(['jobs', 'updates'] as const)('round trips the root %s page without an item', page => {
    const hash = addressOfPlace('machines', undefined, page);
    expect(hash).toBe(machinesFleetHash(page));
    expect(placeOfAddress(hash)).toEqual({ place: 'machines', section: page });
    expect(isMachinesHash(hash)).toBe(true);
    expect(machineOfHash(hash)).toBeUndefined();
    expect(machineItem(undefined, [], page)).toEqual({ part: 'overview', all: page });
  });
  it.each(['jobs', 'updates', 'plans', 'map', 'health', 'node/with%sign', 'node?view=jobs'])('keeps the existing machine %s and its Updates page', id => {
    const item = `${id}/updates`;
    const hash = addressOfPlace('machines', item, 'jobs');
    expect(hash).toBe(`#/machines/${encodeURIComponent(id)}/updates`);
    expect(machineOfHash(hash)).toBe(id);
    expect(machinePartOfHash(hash)).toBe('updates');
    expect(placeOfAddress(hash)).toEqual({ place: 'machines', item });
    expect(machineItem(item, [id], 'jobs')).toEqual({ id, part: 'updates' });
  });
  it.each(['jobs', 'updates'])('keeps a bare machine named %s a machine, even before its snapshot arrives', id => {
    expect(addressOfPlace('machines', id)).toBe(`#/machines/${id}`);
    expect(machineItem(id)).toEqual({ id, part: 'overview' });
  });
});
