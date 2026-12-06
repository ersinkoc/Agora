import { describe, expect, it } from 'vitest';
import { officeUnread } from './unread';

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
