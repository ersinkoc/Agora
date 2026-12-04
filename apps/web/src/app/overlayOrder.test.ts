import { expect, it } from 'vitest';
import { floatingPairsOf } from './overlayOrder';

const cards = [{ id: 'p1' }, { id: 'p2' }];
it('queues every floating join away from Home and My machines, preserving order', () => {
  expect(floatingPairsOf(cards, false, false)).toEqual(cards);
  expect(floatingPairsOf(cards, true, false)).toEqual([]);
  expect(floatingPairsOf(cards, false, true)).toEqual([]);
  expect(floatingPairsOf(undefined, false, false)).toEqual([]);
});
