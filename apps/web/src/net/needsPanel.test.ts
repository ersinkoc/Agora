import { describe, expect, it } from 'vitest';
import { needsPanel } from './needsPanel';

// t-3145: a list says what it shows; the "N things need you" banner is hidden only while every item it counts is in a list on screen.
describe('needsPanel', () => {
  it('a list of everything covers every key, a list of some keys only those, until each goes', () => {
    const before = needsPanel.version();
    const some = needsPanel.show(['n1/r1', 'n1/a1']);
    expect(needsPanel.version()).toBeGreaterThan(before);
    expect(needsPanel.covers('n1/r1')).toBe(true);
    expect(needsPanel.covers('pair:p1')).toBe(false);
    const all = needsPanel.show();
    expect(needsPanel.covers('pair:p1')).toBe(true);
    all();
    all(); // counted once, however often its release runs
    expect(needsPanel.covers('pair:p1')).toBe(false);
    expect(needsPanel.covers('n1/a1')).toBe(true);
    some();
    expect(needsPanel.covers('n1/r1')).toBe(false);
    expect(needsPanel.isShown()).toBe(false);
  });

  it('two lists of the same keys: one going leaves the other counted', () => {
    const one = needsPanel.show(['n1/r1']);
    const two = needsPanel.show(['n1/r1']);
    one();
    expect(needsPanel.covers('n1/r1')).toBe(true);
    two();
    expect(needsPanel.covers('n1/r1')).toBe(false);
  });

  it('keeps its own copy of the keys: changing the caller\'s set later changes nothing', () => {
    const keys = new Set(['n1/r1']);
    const done = needsPanel.show(keys);
    keys.add('n1/r2');
    expect(needsPanel.covers('n1/r2')).toBe(false);
    done();
  });
});
