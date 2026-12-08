// The top bar's right side folds by fit (topFit.ts): the sums, the two steps and the slack. The overlap itself is measured in a real window
// (WebView2 on the freeze tip: 1200/1360/1571/1920 px, online and offline, with the window's own buttons).
import { describe, expect, it } from 'vitest';
import { TOP_FIT_SLACK, foldLevel, needAt, type TopItem, type TopWidths } from './topFit';

const items = (...xs: [TopItem['kind'], number][]): TopItem[] => xs.map(([kind, width]) => ({ kind, width }));
const none: TopWidths = { wide: 0, more: 0, drop: 0 };
// The Windows app offline: the chip, Retry, the wide part, More (always there since t-4268), the sidebar switch, Lock and the window buttons.
const offline = items(['other', 82], ['drop', 56], ['wide', 420], ['more', 28], ['other', 28], ['other', 70], ['other', 146]);

describe('the top bar folds by fit', () => {
  it('sums what each level shows, with the gaps', () => {
    expect(needAt(0, offline, 12, none)).toBe(82 + 28 + 70 + 146 + 420 + 28 + 56 + 6 * 12);
    expect(needAt(1, offline, 12, none)).toBe(82 + 28 + 70 + 146 + 28 + 56 + 5 * 12);
    expect(needAt(2, offline, 12, none)).toBe(82 + 28 + 70 + 146 + 28 + 4 * 12);
  });

  it('counts a hidden part at its last width, and More at a guess before it was ever shown', () => {
    const folded = items(['other', 82], ['more', 28], ['other', 28], ['other', 70], ['other', 146]);
    expect(needAt(0, folded, 12, { wide: 420, more: 28, drop: 56 })).toBe(82 + 28 + 70 + 146 + 420 + 28 + 56 + 6 * 12);
    expect(needAt(1, items(['other', 100]), 0, none)).toBe(100 + 32);
    expect(needAt(0, items(['other', 100]), 0, none)).toBe(100 + 32); // More is there at every level (t-4268)
  });

  it('folds the wide part first, then Retry, each only when the step before does not fit', () => {
    const room0 = needAt(0, offline, 12, none);
    expect(foldLevel(0, offline, 12, none, room0)).toBe(0);
    expect(foldLevel(0, offline, 12, none, room0 - 1)).toBe(1);
    const room1 = needAt(1, offline, 12, none);
    expect(foldLevel(0, offline, 12, none, room1 - 1)).toBe(2);
  });

  it('opens a step again only with room to spare, so it does not flicker at the edge', () => {
    const last = { wide: 420, more: 28, drop: 56 };
    const at1 = items(['other', 82], ['drop', 56], ['more', 28], ['other', 28], ['other', 70], ['other', 146]);
    const need0 = needAt(0, at1, 12, last);
    expect(foldLevel(1, at1, 12, last, need0)).toBe(1);
    expect(foldLevel(1, at1, 12, last, need0 + TOP_FIT_SLACK - 1)).toBe(1);
    expect(foldLevel(1, at1, 12, last, need0 + TOP_FIT_SLACK)).toBe(0);
  });

  it('keeps what it had while there is no layout to measure', () => {
    expect(foldLevel(0, offline, 12, none, 0)).toBe(0);
    expect(foldLevel(2, offline, 12, none, 0)).toBe(2);
  });
});
