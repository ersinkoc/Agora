// ADR-0024 Amendment D, move 2: Home's quiet column, its panel icon's three steps, and where "Finished or failed" is drawn.
import { describe, expect, it } from 'vitest';
import { endedInSide, panelClick, sideForm } from './homeSide';

describe("Home's right column (move 2)", () => {
  it('is the quiet column on Home until the tabs are asked for, and the tabs everywhere else', () => {
    expect(sideForm('home', false)).toBe('quiet');
    expect(sideForm('home', true)).toBe('tabs');
    for (const place of ['agents', 'board', 'chat', 'usage', 'machines', 'settings']) {
      expect(sideForm(place, false)).toBe('tabs');
      expect(sideForm(place, true)).toBe('tabs');
    }
  });

  it("walks Home's panel icon folded → quiet → tabs → folded, one click each", () => {
    let s = { open: false, tabs: false };
    const click = () => { s = panelClick('home', s.open, s.tabs); };
    click(); expect(s).toEqual({ open: true, tabs: false });
    click(); expect(s).toEqual({ open: true, tabs: true });
    click(); expect(s).toEqual({ open: false, tabs: false });
    click(); expect(s).toEqual({ open: true, tabs: false });
  });

  it('opens and folds the sidebar elsewhere, as before, and keeps the tab choice it does not use', () => {
    expect(panelClick('agents', false, false)).toEqual({ open: true, tabs: false });
    expect(panelClick('agents', true, false)).toEqual({ open: false, tabs: false });
    expect(panelClick('agents', true, true)).toEqual({ open: false, tabs: true });
  });

  it('puts "Finished or failed" in the column only while the column is drawn, so the group never goes', () => {
    expect(endedInSide('home', true, false)).toBe(true);
    expect(endedInSide('home', false, false)).toBe(false); // folded, or folded for room
    expect(endedInSide('home', true, true)).toBe(false); // the tabs are open instead
    expect(endedInSide('agents', true, false)).toBe(false);
  });
});
