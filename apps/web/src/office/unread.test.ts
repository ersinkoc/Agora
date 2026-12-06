import { describe, expect, it } from 'vitest';
import { buildingUnread, officeUnread } from './unread';

describe('unread mail in the Office (t-3326, gap 18)', () => {
  it('is the tile\'s own count for a running agent on an online machine', () => {
    expect(officeUnread({ unreadMessages: 3 }, true)).toBe(3);
    expect(officeUnread({ unreadMessages: 1, closed: false }, true)).toBe(1);
  });
  it('shows nothing at 0, for a closed agent, an unknown one, or an offline machine (its count may have changed)', () => {
    expect(officeUnread({ unreadMessages: 0 }, true)).toBe(0);
    expect(officeUnread({}, true)).toBe(0);
    expect(officeUnread({ unreadMessages: 4, closed: true }, true)).toBe(0);
    expect(officeUnread(undefined, true)).toBe(0);
    expect(officeUnread({ unreadMessages: 3 }, false)).toBe(0);
  });
});

describe('a campus building counts its agents with unread mail', () => {
  const agent = (id: string) => ({ id, name: id, state: 'idle' as const });
  const tiles = new Map([['a', { unreadMessages: 2 }], ['b', { unreadMessages: 0 }], ['c', { unreadMessages: 5, closed: true }], ['d', { unreadMessages: 1 }]]);
  const building = { online: true, floors: [{ id: 'f1', name: 'one', agents: [agent('a'), agent('b'), agent('c')], tasks: [] },
    { id: 'f2', name: 'two', agents: [agent('d'), agent('a')], tasks: [] }] };
  it('counts agents, not messages, each once, and leaves out closed ones', () => {
    expect(buildingUnread(building, (id) => tiles.get(id))).toBe(2);
  });
  it('says nothing for an offline machine', () => {
    expect(buildingUnread({ ...building, online: false }, (id) => tiles.get(id))).toBe(0);
  });
});
