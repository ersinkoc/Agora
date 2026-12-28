// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { bringInto } from './bringInto';

const box = () => {
  const el = document.createElement('div');
  Object.defineProperties(el, { clientWidth: { value: 200 }, clientHeight: { value: 100 } });
  el.getBoundingClientRect = () => new DOMRect(10, 20, 200, 100);
  return el;
};

it('brings a place below and to the right into the middle, and leaves one in sight alone', () => {
  const el = box();
  bringInto(el, new DOMRect(510, 320, 40, 20));
  expect([el.scrollLeft, el.scrollTop]).toEqual([500 - 80, 300 - 40]);
  bringInto(el, new DOMRect(50, 60, 40, 20));
  expect([el.scrollLeft, el.scrollTop]).toEqual([420, 260]);
});

it('starts a place larger than the box at its beginning, and goes only up and down when told to', () => {
  const el = box();
  bringInto(el, new DOMRect(510, 320, 400, 300), false);
  expect([el.scrollLeft, el.scrollTop]).toEqual([0, 300 - 8]);
});
