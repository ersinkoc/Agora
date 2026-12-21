// @vitest-environment jsdom
import { expect, it } from 'vitest';
import { fadeTools, fadeSetup } from './scrollFade';

it('marks only the hidden edges of the tools, including negative RTL offsets', () => {
  const row = document.createElement('div');
  Object.defineProperties(row, { scrollWidth: { value: 360 }, clientWidth: { value: 320 } });
  const clean = fadeTools(row);
  expect(row.hasAttribute('data-fade-end')).toBe(true);
  expect(row.hasAttribute('data-fade-start')).toBe(false);
  row.scrollLeft = -40;
  row.dispatchEvent(new Event('scroll'));
  expect(row.hasAttribute('data-fade-end')).toBe(false);
  expect(row.hasAttribute('data-fade-start')).toBe(true);
  clean?.();
});

it('removes the setup fade when the last line is visible', () => {
  const card = document.createElement('div');
  Object.defineProperties(card, { scrollHeight: { value: 240 }, clientHeight: { value: 192 } });
  const clean = fadeSetup(card);
  expect(card.hasAttribute('data-fade-end')).toBe(true);
  card.scrollTop = 48;
  card.dispatchEvent(new Event('scroll'));
  expect(card.hasAttribute('data-fade-end')).toBe(false);
  clean?.();
});
