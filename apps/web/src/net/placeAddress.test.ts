// t-11050 (ADR-0024 Amendment C, S1): every old and new address of a place lands in that place.
import { describe, expect, it } from 'vitest';
import type { PlaceId } from '../shell/place';
import { NEW_ADDRESS, addressOfPlace, placeOfAddress } from './placeAddress';

describe('placeOfAddress', () => {
  it('names the place of each old address', () => {
    expect(placeOfAddress('#/needs')).toEqual({ place: 'needs' });
    expect(placeOfAddress('#/board')).toEqual({ place: 'board' });
    expect(placeOfAddress('#/changes')).toEqual({ place: 'board', item: '*', section: 'changes' });
    expect(placeOfAddress('#/usage')).toEqual({ place: 'usage' });
    expect(placeOfAddress('#/office')).toEqual({ place: 'office' });
    expect(placeOfAddress('#/messages')).toEqual({ place: 'chat' });
  });
  it('keeps the item an old address names', () => {
    expect(placeOfAddress('#/approvals/node-1%2Fapp-9')).toEqual({ place: 'needs', item: 'node-1/app-9' });
    expect(placeOfAddress('#/messages/to-me')).toEqual({ place: 'chat', item: 'to-me' });
    expect(placeOfAddress('#/messages/chan%3Aproject/m-1')).toEqual({ place: 'chat', item: 'chan:project' });
    expect(placeOfAddress('#/approvals/')).toEqual({ place: 'needs' });
    expect(placeOfAddress('#/approvals/%E0%A4%A')).toEqual({ place: 'needs' });
  });
  it('names the place of each new address, with its item and section', () => {
    expect(placeOfAddress('#/home')).toEqual({ place: 'home' });
    expect(placeOfAddress('#/home/needs/node-1%2Fapp-9')).toEqual({ place: 'needs', item: 'node-1/app-9' });
    expect(placeOfAddress('#/home/needs')).toEqual({ place: 'needs' });
    expect(placeOfAddress('#/agents')).toEqual({ place: 'agents' });
    expect(placeOfAddress('#/agents/mac%2Fa1')).toEqual({ place: 'agents', item: 'mac/a1' });
    expect(placeOfAddress('#/projects')).toEqual({ place: 'board' });
    expect(placeOfAddress('#/projects/p1')).toEqual({ place: 'board', item: 'p1' });
    expect(placeOfAddress('#/projects/p1/tasks')).toEqual({ place: 'board', item: 'p1', section: 'tasks' });
    expect(placeOfAddress('#/chat')).toEqual({ place: 'chat' });
    expect(placeOfAddress('#/chat/to-me')).toEqual({ place: 'chat', item: 'to-me' });
    // t-11057: the old filter folders keep their address; Team chat opens All messages with that chip on (or Show activity, for activity).
    for (const filter of ['from-me', 'needs-reply', 'activity']) expect(placeOfAddress(`#/chat/${filter}`)).toEqual({ place: 'chat', item: filter });
  });
  it('keeps old Settings links and opens catalogs and activity inside their sections', () => {
    for (const [hash, item] of [
      ['#/device/flows', 'flows'], ['#/device/passkeys', 'passkeys'], ['#/theme', 'appearance'],
      ['#/catalog', 'appearance/catalog'], ['#/catalog/plugins', 'plugins/catalog'], ['#/audit', 'audit'],
      ['#/settings/terminal/terminal-history', 'terminal/terminal-history'],
    ] as const) expect(placeOfAddress(hash), hash).toEqual({ place: 'settings', item });
    for (const address of ['#/settings', '#/device', '#/settings/%zz', '#/settings/a%2Fb']) {
      expect(placeOfAddress(address)).toEqual({ place: 'settings' });
    }
  });
  it('leaves what is not a place’s address to the rest of the window', () => {
    for (const h of ['', '#', '#/', '#/demo', '#/agent/a1', '#/gallery', '#/boards', '#/needsyou', '#/homes']) {
      expect(placeOfAddress(h), h).toBeUndefined();
    }
  });
  it('gives every old address its new one', () => {
    expect(NEW_ADDRESS['#/needs']).toBe('#/home');
    expect(NEW_ADDRESS['#/board']).toBe('#/projects');
    expect(NEW_ADDRESS['#/messages']).toBe('#/chat');
    expect(NEW_ADDRESS['#/agent']).toBe('#/agents');
    expect(NEW_ADDRESS['#/device']).toBe('#/settings');
  });
});

describe('addressOfPlace (S2: the address the shell writes)', () => {
  it('writes the new form, and reading it back gives the same place and item', () => {
    const moves: [PlaceId, string | undefined][] = [['settings', undefined], ['settings', 'appearance/catalog'], ['settings', 'terminal/a b'], ['settings', 'a:1/b/c'], ['home', undefined], ['needs', undefined], ['needs', 'ap-7'], ['agents', undefined], ['agents', 'laptop:a1'],
      ['board', undefined], ['board', 'id:4f2c'], ['chat', undefined], ['chat', 'm-12'], ['board', 'a/b c?#d']];
    for (const [place, item] of moves) {
      const address = addressOfPlace(place, item);
      expect(address, `${place} ${item}`).toMatch(/^#\/(home|agents|projects|chat|settings)(\/|$)/);
      expect(placeOfAddress(address), address).toEqual(item === undefined ? { place } : { place, item });
    }
    expect(addressOfPlace('board', 'id:4f2c')).toBe('#/projects/id%3A4f2c');
    expect(addressOfPlace('needs', 'ap-7')).toBe('#/home/needs/ap-7');
    // S4: Changes is a tab of Projects now; #/changes lands on All projects (item `*`), written as #/projects/*.
    expect(addressOfPlace('board', '*')).toBe('#/projects/*');
    expect(placeOfAddress('#/projects/*')).toEqual({ place: 'board', item: '*' });
  });
  it('keeps the old address of the places that move later, and writes Settings’ section and row', () => {
    expect(addressOfPlace('usage')).toBe('#/usage');
    expect(addressOfPlace('office')).toBe('#/office');
    for (const place of ['usage', 'office'] as const) expect(placeOfAddress(addressOfPlace(place))).toEqual({ place });
    expect(addressOfPlace('settings', 'terminal/a b')).toBe('#/settings/terminal/a%20b');
  });
  it('writes Machines’ item part by part, the machine’s id whole (S3), and reads it back', () => {
    expect(addressOfPlace('machines')).toBe('#/machines');
    expect(addressOfPlace('machines', 'health')).toBe('#/machines');
    expect(addressOfPlace('machines', 'plans')).toBe('#/machines/plans');
    expect(addressOfPlace('machines', 'map')).toBe('#/machines/map');
    expect(addressOfPlace('machines', 'laptop')).toBe('#/machines/laptop');
    expect(addressOfPlace('machines', 'laptop/updates')).toBe('#/machines/laptop/updates');
    expect(addressOfPlace('machines', 'id:4f2c/permissions')).toBe('#/machines/id%3A4f2c/permissions');
    expect(addressOfPlace('machines', 'n/1 x/settings')).toBe('#/machines/n%2F1%20x/settings');
    for (const item of [undefined, 'plans', 'map', 'laptop', 'laptop/updates', 'id:4f2c/permissions', 'n/1 x', 'n/1 x/settings']) {
      const address = addressOfPlace('machines', item);
      expect(placeOfAddress(address), address).toEqual(item === undefined ? { place: 'machines' } : { place: 'machines', item });
    }
    // The old frame's and the phone's addresses land too, a machine's included.
    expect(placeOfAddress('#/machines/n%2F1%20x')).toEqual({ place: 'machines', item: 'n/1 x' });
    expect(placeOfAddress('#/machines/%E0%A4')).toEqual({ place: 'machines' });
  });
});
