import { Color } from 'three';
import { describe, expect, it } from 'vitest';
import { facadeColour, houseStyle } from './campus';
import type { Palette } from './scenery';

// t-2951 (Office round 2, gap 9): in daylight an offline house is darker than the ground, so it reads as "off", not as missing.
const palette = (daylight: boolean) => ({
  daylight, stone: new Color('#c8c8d0'), muted: new Color('#5a5a66'), houses: [new Color('#88aacc')],
} as unknown as Palette);

it.each([true, false])('keeps custom colours visible and the offline building neutral (daylight %s)', (daylight) => {
  const p = palette(daylight);
  for (const hue of ['#000000', '#ffffff', '#ffbf00'] as const) {
    const c = facadeColour(p, hue);
    const light = c.r * 0.2126 + c.g * 0.7152 + c.b * 0.0722;
    expect(light).toBeGreaterThan(0.05);
    expect(light).toBeLessThan(0.60);
    expect(houseStyle(p, 'a', false, hue)).toEqual(houseStyle(p, 'a', false));
  }
  const amber = facadeColour(p, '#ffbf00');
  expect(amber.r).toBeGreaterThan(amber.g);
  expect(amber.r - amber.b).toBeLessThan(0.4);
});

describe('an offline house', () => {
  it('stands a step darker than the ground in daylight, and keeps the ground tone at night', () => {
    const day = palette(true);
    const off = houseStyle(day, 'workshop', false).facade;
    expect(off.getHex()).not.toBe(day.stone.getHex());
    const luminance = (c: Color) => c.r * 0.2126 + c.g * 0.7152 + c.b * 0.0722;
    expect(luminance(off)).toBeLessThan(luminance(day.stone) - 0.1);
    const night = palette(false);
    expect(houseStyle(night, 'workshop', false).facade.getHex()).toBe(night.stone.getHex());
    expect(houseStyle(day, 'workshop', true).facade.getHex()).toBe(day.houses[0]!.getHex());
  });
});
