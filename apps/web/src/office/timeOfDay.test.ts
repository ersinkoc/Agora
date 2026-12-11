import { describe, expect, it } from 'vitest';
import { isTimeOfDayMode, resolveTimeOfDay, timeOfDayRig } from './timeOfDay';

describe('Office time of day', () => {
  it('maps local hours to day, evening, and night when set to auto', () => {
    const at = (hour: number) => new Date(2026, 11, 11, hour, 30, 0);
    for (const h of [6, 9, 12, 16]) expect(resolveTimeOfDay('auto', at(h))).toBe('day');
    for (const h of [17, 18, 19]) expect(resolveTimeOfDay('auto', at(h))).toBe('evening');
    for (const h of [20, 23, 0, 3, 5]) expect(resolveTimeOfDay('auto', at(h))).toBe('night');
  });

  it('honors explicit presets regardless of local time', () => {
    const noon = new Date(2026, 11, 11, 12, 0, 0);
    expect(resolveTimeOfDay('night', noon)).toBe('night');
    expect(resolveTimeOfDay('evening', noon)).toBe('evening');
    expect(resolveTimeOfDay('day', noon)).toBe('day');
  });

  it('validates persisted mode values', () => {
    expect(isTimeOfDayMode('auto')).toBe(true);
    expect(isTimeOfDayMode('day')).toBe(true);
    expect(isTimeOfDayMode('evening')).toBe(true);
    expect(isTimeOfDayMode('night')).toBe(true);
    expect(isTimeOfDayMode('midnight')).toBe(false);
    expect(isTimeOfDayMode(null)).toBe(false);
  });

  it('dims ambient light and boosts window glow at night in both themes', () => {
    for (const daylightTheme of [true, false]) {
      const day = timeOfDayRig('day', daylightTheme);
      const evening = timeOfDayRig('evening', daylightTheme);
      const night = timeOfDayRig('night', daylightTheme);
      expect(night.ambientIntensity).toBeLessThan(day.ambientIntensity);
      expect(evening.sunPosition[1]).toBeLessThan(day.sunPosition[1]);
      expect(night.windowGlow).toBeGreaterThan(evening.windowGlow);
      expect(evening.windowGlow).toBeGreaterThan(day.windowGlow);
    }
  });
});
