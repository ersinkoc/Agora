// The six colours a theme never sets (ADR-0113 amendment of 2026-12-20, ADR-0024 Amendment D): the window's ground behind the canvas,
// the inset under code, diffs and the terminal, the side column, and the brand gradient's two ends with the ink on them. They follow
// from colours every theme already has, so no theme file changes and an older window reads every theme as before. A test holds them to
// one set of vectors (derived.vectors.json), which the terminal client reads too once it draws `ground` (ADR-0024 Amendment D, N1a-2).
// The vectors' shape is the contract both clients read, the file itself and never a copy: an array of
// `{ name, scheme: 'dark' | 'light', flat: boolean, input: { surface-0, surface-1, surface-2, text, accent, on-accent }, derived: { …six } }`.
// Pure functions: nothing here touches the DOM.

export type DerivedName = 'ground' | 'inset' | 'side' | 'brand-from' | 'brand-to' | 'on-brand';
export const DERIVED_NAMES: readonly DerivedName[] = ['ground', 'inset', 'side', 'brand-from', 'brand-to', 'on-brand'];
export type Derived = Record<DerivedName, string>;

// What the six follow from: the tokens a person sets instead (the editor's and a refusal's "set … instead").
export const DERIVED_FROM: Readonly<Record<DerivedName, 'surface-0' | 'accent'>> = {
  ground: 'surface-0', inset: 'surface-0', side: 'surface-0', 'brand-from': 'accent', 'brand-to': 'accent', 'on-brand': 'accent',
};

export interface DeriveInput {
  'surface-0': string; 'surface-1': string; 'surface-2': string; text: string; accent: string; 'on-accent': string;
}

const rgb = (hex: string): [number, number, number] => [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16) / 255) as [number, number, number];
const byte = (v: number) => Math.max(0, Math.min(255, Math.round(v * 255))).toString(16).padStart(2, '0');
const hex = (c: readonly number[]) => `#${c.map(byte).join('')}`;
const lin = (c: number) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const unlin = (c: number) => (c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055);

/** `a` taken `p` of the way to `b`, in sRGB as written (the way a person reads a hex value), rounded to whole bytes. */
export function mixHex(a: string, b: string, p: number): string {
  const x = rgb(a);
  const y = rgb(b);
  return hex(x.map((v, i) => v * (1 - p) + (y[i] as number) * p));
}

function luminance(h: string): number {
  const [r, g, b] = rgb(h).map(lin) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
const ratio = (a: string, b: string) => {
  const x = luminance(a);
  const y = luminance(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
};

/** OKLCH (lightness 0–1, chroma, hue in degrees) of a hex colour. */
export function oklch(h: string): [number, number, number] {
  const [r, g, b] = rgb(h).map(lin) as [number, number, number];
  const cbrt = (v: number) => Math.sign(v) * Math.abs(v) ** (1 / 3);
  const l = cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
  const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
  const B = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  return [L, Math.hypot(A, B), (((Math.atan2(B, A) * 180) / Math.PI) % 360 + 360) % 360];
}

function linearOf(L: number, C: number, H: number): [number, number, number] {
  const a = C * Math.cos((H * Math.PI) / 180);
  const b = C * Math.sin((H * Math.PI) / 180);
  const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960771 * l - 0.7034186147 * m + 1.707612701 * s,
  ];
}

/** The hex colour of an OKLCH value. Out of sRGB, its chroma shrinks by 5 % a step (at most 80) until it fits, keeping hue and lightness. */
export function fromOklch(L: number, C: number, H: number): string {
  let c = linearOf(L, C, H);
  for (let i = 0; i < 80 && !c.every((v) => v >= -1e-6 && v <= 1 + 1e-6); i++) { C *= 0.95; c = linearOf(L, C, H); }
  return hex(c.map((v) => unlin(Math.max(0, Math.min(1, v)))));
}

const WHITE = '#ffffff';

/** The brand gradient's two ends: the accent at lightness 0.555, its hue turned −17° and +13°, its chroma kept (×1.2 and ×1.3, at most
 *  0.22 and 0.24), darkened 0.02 a step until white reads at 4.5:1 on both ends. */
export function brandOf(accent: string): { from: string; to: string } {
  const [, C, H] = oklch(accent);
  let from = WHITE;
  let to = WHITE;
  for (let L = 0.555; L > 0.2; L -= 0.02) {
    from = fromOklch(L, Math.min(0.22, C * 1.2), H - 17);
    to = fromOklch(L, Math.min(0.24, C * 1.3), H + 13);
    if (ratio(WHITE, from) >= 4.5 && ratio(WHITE, to) >= 4.5) break;
  }
  return { from, to };
}

/** The six derived colours of one scheme of a theme. `flat` (the chrome word `layout: flat`, and High contrast always) keeps today's window:
 *  no ground or side step, code on `surface-2`, and the brand is the accent itself with its own ink. */
export function deriveColours(t: DeriveInput, scheme: 'dark' | 'light', flat = false): Derived {
  if (flat) {
    return { ground: t['surface-0'], inset: t['surface-2'], side: t['surface-0'], 'brand-from': t.accent, 'brand-to': t.accent, 'on-brand': t['on-accent'] };
  }
  const ground = scheme === 'dark' ? mixHex(t['surface-0'], '#000000', 0.45) : mixHex(t['surface-0'], t.text, 0.05);
  const inset = scheme === 'dark' ? mixHex(t['surface-0'], ground, 0.5) : mixHex(t['surface-2'], t.text, 0.03);
  const side = scheme === 'dark' ? mixHex(t['surface-0'], t['surface-1'], 0.5) : mixHex(t['surface-0'], ground, 0.5);
  const brand = brandOf(t.accent);
  return { ground, inset, side, 'brand-from': brand.from, 'brand-to': brand.to, 'on-brand': WHITE };
}
