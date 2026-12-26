export type TimeOfDayPreset = 'day' | 'evening' | 'night';
export type TimeOfDayMode = 'auto' | TimeOfDayPreset;

export const TIME_OF_DAY_STORAGE_KEY = 'agora.office.timeOfDay';

export function isTimeOfDayMode(value: string | null): value is TimeOfDayMode {
  return value === 'auto' || value === 'day' || value === 'evening' || value === 'night';
}

export function resolveTimeOfDay(mode: TimeOfDayMode, now: Date = new Date()): TimeOfDayPreset {
  if (mode !== 'auto') return mode;
  const hour = now.getHours();
  if (hour >= 6 && hour < 17) return 'day';
  if (hour >= 17 && hour < 20) return 'evening';
  return 'night';
}

export interface TimeOfDayRig {
  skyTop: string;
  skyBottom: string;
  sunColor: string;
  sunIntensity: number;
  sunPosition: readonly [number, number, number];
  ambientSky: string;
  ambientGround: string;
  ambientIntensity: number;
  fillColor: string;
  fillIntensity: number;
  rimColor: string;
  rimIntensity: number;
  envIntensity: number;
  exposure: number;
  /** How strongly lamps, screens and active building windows glow (`0` = muted glass, `1` = warm lit at night). */
  windowGlow: number;
}

export function timeOfDayRig(preset: TimeOfDayPreset, daylightTheme: boolean): TimeOfDayRig {
  switch (preset) {
    case 'day':
      return {
        skyTop: daylightTheme ? '#cce6ff' : 'transparent',
        skyBottom: daylightTheme ? '#fff7e6' : 'transparent',
        sunColor: daylightTheme ? '#ffe1ac' : '#f2ece6',
        sunIntensity: daylightTheme ? 1.85 : 2.05,
        sunPosition: [-1.15, 0.85, 0.65],
        ambientSky: daylightTheme ? '#eef2fb' : '#dce6fa',
        ambientGround: daylightTheme ? '#d2d4df' : '#64687a',
        ambientIntensity: daylightTheme ? 0.65 : 0.95,
        fillColor: daylightTheme ? '#c7d8f5' : '#8aa4d6',
        fillIntensity: daylightTheme ? 0.45 : 0.85,
        rimColor: daylightTheme ? '#d9e5fa' : '#b2c8f0',
        rimIntensity: daylightTheme ? 0.65 : 1.05,
        envIntensity: daylightTheme ? 0.30 : 0.34,
        exposure: daylightTheme ? 0.68 : 1.15,
        windowGlow: 0,
      };
    case 'evening':
      return {
        skyTop: daylightTheme ? '#c9888c' : '#2f1c36',
        skyBottom: daylightTheme ? '#f2be8f' : '#18142b',
        sunColor: '#ff9447',
        sunIntensity: daylightTheme ? 2.25 : 2.1,
        sunPosition: [1.65, 0.34, 0.72],
        ambientSky: daylightTheme ? '#f0a684' : '#c3add8',
        ambientGround: daylightTheme ? '#4c3b5c' : '#685873',
        ambientIntensity: daylightTheme ? 0.78 : 0.90,
        fillColor: '#a6bafa',
        fillIntensity: daylightTheme ? 0.55 : 0.65,
        rimColor: '#ffb570',
        rimIntensity: 0.75,
        envIntensity: daylightTheme ? 0.36 : 0.32,
        exposure: daylightTheme ? 1.02 : 1.08,
        windowGlow: 0.72,
      };
    case 'night':
      return {
        skyTop: daylightTheme ? '#0c1428' : '#050812',
        skyBottom: daylightTheme ? '#18274a' : '#0c152b',
        sunColor: '#7ea8ff',
        sunIntensity: daylightTheme ? 0.62 : 0.60,
        sunPosition: [-0.92, 0.72, -0.58],
        ambientSky: '#a7bff3',
        ambientGround: '#6c6383',
        ambientIntensity: daylightTheme ? 0.60 : 0.80,
        fillColor: '#ffc480',
        fillIntensity: daylightTheme ? 0.72 : 0.83,
        rimColor: '#72a0ff',
        rimIntensity: 0.48,
        envIntensity: 0.26,
        exposure: daylightTheme ? 1.02 : 1.12,
        windowGlow: 1,
      };
  }
}
