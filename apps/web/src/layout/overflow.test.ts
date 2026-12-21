import { describe, expect, it } from 'vitest';
import { hiddenTabs, moreRoom, scrollEdges, squeezeLevel, stripOverflow, tabSignal } from './overflow';

describe('scrollEdges', () => {
  it('has nothing to scroll when the tabs fit', () => {
    expect(scrollEdges({ scrollLeft: 0, clientWidth: 400, scrollWidth: 400 })).toEqual({ overflowing: false, start: false, end: false });
    expect(scrollEdges({ scrollLeft: 0, clientWidth: 400, scrollWidth: 400.5 }).overflowing).toBe(false);
  });
  it('fades the end first, both ends in the middle, the start at the end', () => {
    expect(scrollEdges({ scrollLeft: 0, clientWidth: 300, scrollWidth: 900 })).toEqual({ overflowing: true, start: false, end: true });
    expect(scrollEdges({ scrollLeft: 200, clientWidth: 300, scrollWidth: 900 })).toEqual({ overflowing: true, start: true, end: true });
    expect(scrollEdges({ scrollLeft: 600, clientWidth: 300, scrollWidth: 900 })).toEqual({ overflowing: true, start: true, end: false });
  });
  // t-4664: the "more" button takes room from the row it measures; tabs that fit once it is gone do not overflow, so it goes.
  it('does not overflow when the tabs fit the room the "more" button would give back', () => {
    expect(scrollEdges({ scrollLeft: 0, clientWidth: 755, scrollWidth: 759 }).overflowing).toBe(true);
    expect(scrollEdges({ scrollLeft: 0, clientWidth: 755, scrollWidth: 759 }, 44).overflowing).toBe(false);
    expect(scrollEdges({ scrollLeft: 0, clientWidth: 755, scrollWidth: 820 }, 44).overflowing).toBe(true);
  });
  it('reads a negative scrollLeft (a right-to-left row) by its size', () => {
    expect(scrollEdges({ scrollLeft: -600, clientWidth: 300, scrollWidth: 900 })).toEqual({ overflowing: true, start: true, end: false });
  });
});

describe('hiddenTabs', () => {
  const view = { left: 100, right: 400 };
  it('lists the tabs cut by either edge, in order', () => {
    const tabs = [{ id: 'a', left: 60, right: 160 }, { id: 'b', left: 160, right: 260 }, { id: 'c', left: 260, right: 360 }, { id: 'd', left: 360, right: 460 }, { id: 'e', left: 460, right: 560 }];
    expect(hiddenTabs(view, tabs)).toEqual(['a', 'd', 'e']);
  });
  it('lists none when every tab is inside', () => {
    expect(hiddenTabs(view, [{ id: 'a', left: 100, right: 250 }, { id: 'b', left: 250.5, right: 400.4 }])).toEqual([]);
  });
});

// CI run 48301579219: at 1540 px the strip was 784 px and its fourth tab reached past it by a pixel and a fraction. That tab was cut
// (it is out of view by more than a pixel), while the "more" button stayed away, because the browser's rounded `scrollWidth` said the
// row overflowed by one pixel only: a tab out of reach and an empty "+N".
describe('stripOverflow (t-5159 follow-up)', () => {
  const view = { left: 100, right: 884 };
  const row = (spill: number) => [{ id: 'a', left: 100, right: 279 }, { id: 'b', left: 279, right: 491 }, { id: 'c', left: 491, right: 688 }, { id: 'd', left: 688, right: 884 + spill }];
  // What the page reports: rectangles in fractions of a pixel, `scrollWidth` rounded.
  const scroll = (spill: number, width = 784) => ({ scrollLeft: 0, clientWidth: width, scrollWidth: width + Math.max(0, Math.round(spill)) });
  it('shows the "more" button whenever a tab is out of view, at every fraction of a pixel', () => {
    for (let tenth = 0; tenth <= 30; tenth++) {
      const spill = tenth / 10;
      const o = stripOverflow(scroll(spill), view, row(spill));
      expect(o.overflowing, `${spill} px past the strip`).toBe(o.hidden.length > 0);
    }
  });
  it('with the button in the row, keeps it exactly when the tabs would not fit the row without it', () => {
    const more = 44;
    const narrow = { left: 100, right: 884 - more };
    for (let tenth = 0; tenth <= 30; tenth++) {
      const spill = tenth / 10;
      const o = stripOverflow(scroll(spill + more, 784 - more), narrow, row(spill), more);
      expect(o.overflowing, `${spill} px past the row without the button`).toBe(hiddenTabs(view, row(spill)).length > 0);
    }
  });
});

describe('moreRoom (t-12201)', () => {
  it('is the button\'s width in a row with room for it', () => expect(moreRoom(202, 0, 28)).toBe(28));
  it('counts what else the row holds', () => expect(moreRoom(202, 180, 28)).toBe(22));
  it('is no more than the strip would have without the button', () => expect(moreRoom(30, 0, 44)).toBe(30));
  it('is nothing in a row with no room at all', () => {
    expect(moreRoom(0, 0, 44)).toBe(0);
    expect(moreRoom(40, 60, 44)).toBe(0);
  });
  it('is nothing without a button', () => expect(moreRoom(202, 0, 0)).toBe(0));
});

describe('tabSignal', () => {
  const tabs = [{ id: 'a' }, { id: 'b', working: true }, { id: 'c', failed: true }, { id: 'd', needsYou: true }];
  it('says what is worth knowing about the hidden tabs: needs you, then failed, then working', () => {
    expect(tabSignal(tabs, ['a', 'b', 'c', 'd'])).toBe('needs-you');
    expect(tabSignal(tabs, ['a', 'b', 'c'])).toBe('failed');
    expect(tabSignal(tabs, ['a', 'b'])).toBe('working');
  });
  it('says nothing when nothing hidden is of note, and ignores tabs that are in view', () => {
    expect(tabSignal(tabs, ['a'])).toBeUndefined();
    expect(tabSignal(tabs, [])).toBeUndefined();
    expect(tabSignal(tabs, ['a', 'b'])).not.toBe('needs-you'); // the tab that needs you is in view
  });
});

// t-5159: a tab gives way one step at a time until it fits its frame, and never past the avatar, the state and the ×.
describe('squeezeLevel', () => {
  it('is 0 for a tab that fits as it is, without drawing it at another level', () => {
    const drawn: number[] = [];
    expect(squeezeLevel((l) => { drawn.push(l); return true; })).toBe(0);
    expect(drawn).toEqual([0]);
  });
  it('is the first level that fits, tried in order', () => {
    const drawn: number[] = [];
    expect(squeezeLevel((l) => { drawn.push(l); return l >= 2; })).toBe(2);
    expect(drawn).toEqual([0, 1, 2]);
  });
  it('stops at the last level when nothing fits', () => {
    expect(squeezeLevel(() => false)).toBe(6);
    expect(squeezeLevel(() => false, undefined, 2)).toBe(2);
  });
  it('lets the number and the finished check go before the name is cut', () => {
    // It fits at once, but its words are cut until the number has gone.
    expect(squeezeLevel(() => true, (l) => l >= 1)).toBe(1);
    // Its words are cut at every level that shows the name: the name stays, alone, cut.
    expect(squeezeLevel(() => true, () => false)).toBe(2);
    // It fits only once the name has gone: whether words are cut no longer matters.
    expect(squeezeLevel((l) => l >= 4, () => false)).toBe(4);
  });
});
