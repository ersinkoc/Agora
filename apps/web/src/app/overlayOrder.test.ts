// Real-machine run 2026-12-03 (macOS F2): when a machine asks to join, one dialog at a time.
import { expect, it } from 'vitest';
import { addressCardWaits, floatingPairOf, shownInFullKey } from './overlayOrder';

const cards = [{ id: 'p1' }, { id: 'p2' }];

it('floats the first request to join away from Home and My machines only', () => {
  expect(floatingPairOf(cards, false, false)).toEqual({ id: 'p1' });
  expect(floatingPairOf(cards, true, false)).toBeUndefined();
  expect(floatingPairOf(cards, false, true)).toBeUndefined();
  expect(floatingPairOf([], false, false)).toBeUndefined();
  expect(floatingPairOf(undefined, false, false)).toBeUndefined();
});

it('names the floating request for the attention layer, which then opens no card for it', () => {
  expect(shownInFullKey({ id: 'p1' })).toBe('pair:p1');
  expect(shownInFullKey(undefined)).toBeUndefined();
});

it('holds the address card back only while a request is on screen as a dialog, not for one put off or waiting in a list', () => {
  expect(addressCardWaits(true, false)).toBe(true);
  expect(addressCardWaits(false, true)).toBe(true);
  expect(addressCardWaits(false, false)).toBe(false);
});
