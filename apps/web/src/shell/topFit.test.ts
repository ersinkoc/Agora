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

// white/agent-85's WebView2 check at 150 % (t-4268): at 1280 px offline even step 2 left the chip ("Offline", "Connecting…") over the
// search by 40-53 px. Step 3 makes the chip a dot and Lock its icon, their words kept as tooltip and accessible name.
describe('the third step', () => {
  // The Windows app at 150 %, offline: the chip (its word 41 px wide, a dot of 8 instead), More, the sidebar switch, Lock (its word
  // 34 px) and the window buttons, in a 281 px column.
  const tight: TopItem[] = [{ kind: 'other', width: 60, cut: 33 }, { kind: 'drop', width: 50 }, { kind: 'more', width: 28 }, { kind: 'other', width: 28 }, { kind: 'other', width: 62, cut: 34 }, { kind: 'other', width: 138 }];

  it('takes off what each item says it can lose, and hides Retry as step 2 does', () => {
    expect(needAt(3, tight, 12, none)).toBe(60 - 33 + 28 + 28 + 62 - 34 + 138 + 4 * 12);
    expect(needAt(2, tight, 12, none)).toBe(60 + 28 + 28 + 62 + 138 + 4 * 12);
  });

  it('is taken only when step 2 does not fit, and given back with room to spare', () => {
    const room2 = needAt(2, tight, 12, none);
    expect(foldLevel(0, tight, 12, none, room2)).toBe(2);
    expect(foldLevel(0, tight, 12, none, room2 - 1)).toBe(3);
    expect(foldLevel(3, tight, 12, none, room2)).toBe(3);
    expect(foldLevel(3, tight, 12, none, room2 + TOP_FIT_SLACK)).toBe(2);
  });
});
