import { Color } from 'three';
import { describe, expect, it } from 'vitest';
import { houseStyle } from './campus';
import type { Palette } from './scenery';

// t-2951 (Office round 2, gap 9): in daylight an offline house is darker than the ground, so it reads as "off", not as missing.
const palette = (daylight: boolean) => ({
  daylight, stone: new Color('#c8c8d0'), muted: new Color('#5a5a66'), houses: [new Color('#88aacc')],
} as unknown as Palette);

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
