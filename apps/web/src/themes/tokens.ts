import { customTheme } from './custom';
import { chooseIconSet } from '../components/iconSets';
import { type Corners, shapeRadii } from './shape';
import {
  ANSI, ANSI_NAMES, CHROME_NAMES, DEFAULT_CHROME, DEFAULT_TEXT, REGIONS, REGION_PARTS, SYNTAX_KEYS, TERMINAL_KEYS, type AnsiName, type CardLook, type Chrome, type FloorItem, type LookExtras,
  type RegionName, type SyntaxKey, type TerminalKey, TERMINAL_SIDE_VARS, type TextStyle, chromeData, noExtras, regionVar, syntaxVar, terminalVar,
} from './look';
import { replaceHidden } from '../net/hidden';
import { DERIVED_FROM, deriveColours } from './derived';
import { type Control, INDICATORS, type KitColour, ROLE_TOKEN, TINT_ROLES, type TintRole, TINT_STRENGTH, kitPalette, mix, roleColours, tints } from './tints';

// Themes are data (ADR-0068 rung 2, docs/ux/themes.md): a theme file names design tokens from design/tokens.css and their values.
// This module is the one door from untrusted text (an imported file, this browser's storage) into a theme: it never throws, refuses
// unknown or invalid tokens, refuses colours whose text would be hard to read on its surfaces (WCAG 2.2 AA), and warns about text
// that would be hard to read or see in the widget kit's colours (its coloured backgrounds, the red, agent badges, control indicators).
// Nothing here touches the DOM.

export const THEME_FORMAT = 1;
export const MAX_NAME = 60;
const MAX_FONT = 200;

export type Scheme = 'dark' | 'light';
type Kind = { kind: 'color' } | { kind: 'font' } | { kind: 'px'; min: number; max: number };

// The tokens a theme may set, in the order the editor shows them. Each is a CSS variable of the same name (`--surface-0`).
export const TOKENS = {
  'surface-0': { kind: 'color' },
  'surface-1': { kind: 'color' },
  'surface-2': { kind: 'color' },
  border: { kind: 'color' },
  text: { kind: 'color' },
  'text-muted': { kind: 'color' },
  accent: { kind: 'color' },
  'on-accent': { kind: 'color' },
  'state-working': { kind: 'color' },
  'state-needs-you': { kind: 'color' },
  'state-finished': { kind: 'color' },
  'state-idle': { kind: 'color' },
  'state-unknown': { kind: 'color' },
  'font-ui': { kind: 'font' },
  'font-mono': { kind: 'font' },
  'text-16': { kind: 'px', min: 12, max: 24 },
  'space-1': { kind: 'px', min: 3, max: 6 },
  'radius-xs': { kind: 'px', min: 0, max: 16 },
  'radius-s': { kind: 'px', min: 0, max: 24 },
  'radius-m': { kind: 'px', min: 0, max: 32 },
  'radius-l': { kind: 'px', min: 0, max: 40 },
} as const satisfies Record<string, Kind>;
export type TokenName = keyof typeof TOKENS;
export type Tokens = Record<TokenName, string>;
export type ColourToken = { [K in TokenName]: (typeof TOKENS)[K]['kind'] extends 'color' ? K : never }[TokenName];
export const TOKEN_NAMES = Object.keys(TOKENS) as TokenName[];
export const COLOR_TOKENS = TOKEN_NAMES.filter((n) => TOKENS[n].kind === 'color');
export const kindOf = (name: TokenName): Kind => TOKENS[name];
export const isTokenName = (n: string): n is TokenName => Object.prototype.hasOwnProperty.call(TOKENS, n);

// Tokens that exist in design/tokens.css but follow from another: a theme sets the one they follow.
export const DERIVED: Readonly<Record<string, TokenName>> = {
  'text-12': 'text-16', 'text-13': 'text-16', 'text-14': 'text-16', 'text-20': 'text-16', 'text-28': 'text-16',
  'space-2': 'space-1', 'space-3': 'space-1', 'space-4': 'space-1', 'space-6': 'space-1', 'space-8': 'space-1',
  // ADR-0113 amendment of 2026-12-20: the ground, inset, side and brand colours follow from the surfaces and the accent (derived.ts).
  ...DERIVED_FROM,
};

// One scheme's colours (theme format 2, look.ts): the tokens, and the regions, terminal and syntax colours the theme sets.
export interface Look extends LookExtras { tokens: Tokens }
export type Looks = Partial<Record<Scheme, Look>>;

export interface Theme {
  id: string;
  name: string; // a user theme's own name; a built-in theme's is a locale key (`nameKey`)
  nameKey?: string;
  // The first scheme the theme has (dark before light) and its tokens: what a caller that knows one scheme reads.
  scheme: Scheme;
  tokens: Tokens;
  builtIn?: boolean;
  // A starter theme (starter.ts): read-only like a built-in one, listed in its own group, with where its colours come from.
  starter?: { project: string; licence: string };
  // Format 2 (ADR-0113): a look per scheme the theme has, and its chrome and text. A theme without them is a format-1 theme of
  // `scheme`: one look, today's chrome and text (`looksOf`, `chromeOf`, `textOf`).
  looks?: Looks;
  chrome?: Chrome;
  text?: TextStyle;
  // ADR-0113 amendment of 2026-12-20: the card look the theme suggests, used only under "Follow the theme". Absent: none.
  card?: CardLook;
  // ADR-0113 decision 6: installed from the hub's community catalog, with its id there and the version installed. Kept beside the
  // theme's file, never in it, so an export is the theme alone.
  catalog?: CatalogOrigin;
}
export interface CatalogOrigin { id: string; version: number }
export const looksOf = (t: Pick<Theme, 'scheme' | 'tokens' | 'looks'>): Looks => t.looks ?? { [t.scheme]: { tokens: t.tokens, ...noExtras() } };
export const chromeOf = (t: Pick<Theme, 'chrome'>): Chrome => t.chrome ?? DEFAULT_CHROME;
export const textOf = (t: Pick<Theme, 'text'>): TextStyle => t.text ?? DEFAULT_TEXT;
export const schemesOf = (t: Pick<Theme, 'scheme' | 'tokens' | 'looks'>): Scheme[] => (['dark', 'light'] as const).filter((s) => !!looksOf(t)[s]);
export const hasScheme = (t: Pick<Theme, 'scheme' | 'tokens' | 'looks'>, s: Scheme) => !!looksOf(t)[s];

const FONT_UI = "'Inter Variable', Inter, system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif";
const FONT_MONO = "ui-monospace, 'SF Mono', 'JetBrains Mono', Menlo, Consolas, monospace";
const SHAPE = { 'font-ui': FONT_UI, 'font-mono': FONT_MONO, 'text-16': '16px', 'space-1': '4px', 'radius-xs': '4px', 'radius-s': '6px', 'radius-m': '8px', 'radius-l': '10px' } as const;
// The corners every theme had until t-15766. A person's theme is kept with every number written out, so one that never asked for corners of
// its own still names these four, or, made from Large text or Sand, their four: exactly these say nothing, and the theme is drawn in
// today's. Only where it is drawn: the kept theme and its file stay as they are. A theme that names any other set keeps it.
const CORNERS = ['radius-xs', 'radius-s', 'radius-m', 'radius-l'] as const;
const OLD_CORNERS = [[[8, 12, 14, 20], [4, 6, 8, 10]], [[10, 14, 16, 24], [5, 7, 9, 12]]] as const;
export const drawnTokens = (tokens: Tokens): Tokens => {
  const now = OLD_CORNERS.find(([old]) => CORNERS.every((n, i) => tokens[n] === `${old[i]}px`))?.[1];
  return now ? { ...tokens, ...Object.fromEntries(CORNERS.map((n, i) => [n, `${now[i]}px`])) } : tokens;
};

// The two defaults are design/tokens.css itself (a test holds them equal), so the page looks the same before and after this runs. Since
// 2026-12-20 they are Nightfall's two sides (ADR-0024 Amendment D); the values before it are the Classic starter theme (starter/classic.json).
const DARK: Tokens = {
  'surface-0': '#0b0d16', 'surface-1': '#121522', 'surface-2': '#1a1e2e', border: '#2a2f45', text: '#eef0f8', 'text-muted': '#8f94ab',
  accent: '#8c7dff', 'on-accent': '#0b0a1a', 'state-working': '#60a5fa', 'state-needs-you': '#fbbf24', 'state-finished': '#4ade80',
  'state-idle': '#8b8b96', 'state-unknown': '#8f8f9b', ...SHAPE,
};
const LIGHT: Tokens = {
  'surface-0': '#f5f6fb', 'surface-1': '#ffffff', 'surface-2': '#f0f1f8', border: '#d7dae8', text: '#11131d', 'text-muted': '#585e76',
  accent: '#5145e6', 'on-accent': '#ffffff', 'state-working': '#175fb5', 'state-needs-you': '#965200', 'state-finished': '#146c36',
  'state-idle': '#5b5b68', 'state-unknown': '#6a6a76', ...SHAPE,
};
export const baseTokens = (scheme: Scheme): Tokens => (scheme === 'light' ? LIGHT : DARK);

const builtIn = (id: string, scheme: Scheme, tokens: Partial<Tokens> = {}): Theme =>
  ({ id, name: id, nameKey: `theme-name-${id}`, scheme, builtIn: true, tokens: { ...baseTokens(scheme), ...tokens } });

export const BUILT_IN: readonly Theme[] = [
  builtIn('dark', 'dark'),
  builtIn('light', 'light'),
  // Pure black and white, borders you can see, a yellow accent: for low vision and bright rooms.
  builtIn('high-contrast', 'dark', {
    'surface-0': '#000000', 'surface-1': '#0a0a0a', 'surface-2': '#1c1c1c', border: '#9a9a9a', text: '#ffffff', 'text-muted': '#e2e2e2',
    accent: '#ffd60a', 'on-accent': '#000000', 'state-working': '#7cc4ff', 'state-needs-you': '#ffb000', 'state-finished': '#4ff08d',
    'state-idle': '#d0d0d0', 'state-unknown': '#b4b4b4',
  }),
  // The dark colours with everything a quarter larger (text and the spacing around it).
  builtIn('large-text', 'dark', { 'text-16': '20px', 'radius-xs': '5px', 'radius-s': '7px', 'radius-m': '9px', 'radius-l': '12px' }),
  // A cool blue-grey dark with a teal accent.
  builtIn('slate', 'dark', {
    'surface-0': '#0f1419', 'surface-1': '#151c24', 'surface-2': '#1e2732', border: '#2a3541', text: '#e6edf3', 'text-muted': '#9fb0c0',
    accent: '#5cc8c2', 'on-accent': '#062320', 'state-working': '#7aa2f7', 'state-needs-you': '#e0af68', 'state-finished': '#9ece6a',
    'state-idle': '#8b98a5', 'state-unknown': '#8593a1',
  }),
  // A warm paper-like light with a terracotta accent and softer corners.
  builtIn('sand', 'light', {
    'surface-0': '#f5f1e8', 'surface-1': '#fbf8f2', 'surface-2': '#ece5d6', border: '#ddd3c0', text: '#2b2620', 'text-muted': '#5e5446',
    accent: '#9a4a1f', 'on-accent': '#ffffff', 'state-working': '#2f6690', 'state-needs-you': '#8a5300', 'state-finished': '#3b6e2a',
    'state-idle': '#5e5446', 'state-unknown': '#6c6356', 'radius-xs': '5px', 'radius-s': '7px', 'radius-m': '9px', 'radius-l': '12px',
  }),
];
export const DEFAULT_THEME: Record<Scheme, string> = { dark: 'dark', light: 'light' };

// ---- Values -------------------------------------------------------------------------------------------------------------------

const HEX = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i;
// A font list: family names, quoted or not, separated by commas. No CSS punctuation that could end the declaration.
const FONT = /^[A-Za-z0-9 _.,'"-]+$/;
const PX = /^(\d{1,3}(\.\d{1,2})?)px$/;

// A token's value in its canonical form (colours as lowercase #rrggbb, sizes as `Npx`), or undefined when it is not valid.
export function readValue(name: TokenName, v: unknown): string | undefined {
  const k = kindOf(name);
  if (k.kind === 'color') {
    if (typeof v !== 'string' || !HEX.test(v.trim())) return undefined;
    const h = v.trim().toLowerCase();
    return h.length === 4 ? `#${h[1]}${h[1]}${h[2]}${h[2]}${h[3]}${h[3]}` : h;
  }
  if (k.kind === 'font') {
    if (typeof v !== 'string') return undefined;
    const f = v.trim().replace(/\s+/g, ' ');
    if (!f || f.length > MAX_FONT || !FONT.test(f)) return undefined;
    // A font list is family names separated by commas outside quotes. A quoted family opens and closes with the same quote;
    // counting quote marks let names with one of each through, which CSS cannot parse.
    const parts: string[] = [];
    let part = '';
    let quote: string | undefined;
    for (const c of f) {
      if (quote) {
        if (c === quote) quote = undefined;
      } else if (c === "'" || c === '"') quote = c;
      else if (c === ',') { parts.push(part); part = ''; continue; }
      part += c;
    }
    if (quote) return undefined;
    parts.push(part);
    for (const raw of parts) {
      const family = raw.trim();
      if (!family) return undefined;
      const first = family[0];
      if (first === "'" || first === '"') {
        if (family.length < 3 || family.at(-1) !== first || family.slice(1, -1).includes(first)) return undefined;
      } else if (family.includes("'") || family.includes('"')) return undefined;
    }
    return f;
  }
  const n = typeof v === 'number' ? v : typeof v === 'string' && PX.test(v.trim()) ? Number(PX.exec(v.trim())?.[1]) : NaN;
  return Number.isFinite(n) && n >= k.min && n <= k.max ? `${Math.round(n * 100) / 100}px` : undefined;
}
export const pxOf = (v: string): number => Number.parseFloat(v);

// ---- Agent colours -------------------------------------------------------------------------------------------------------------

// The colours agents are told apart by (an agent's avatar, the second word of its name: design/tokens.css `--agent-*`). They are
// not theme tokens a person sets: a theme gets the set that shows best on its own surfaces, whatever its scheme says (a theme in the
// Light slot may have dark surfaces). Dark and Light draw them from design/tokens.css; a test keeps these values equal to it.
export const AGENT_COLOUR_NAMES = ['amber', 'teal', 'violet', 'rose', 'slate', 'sky', 'mint'] as const;
export type AgentColourName = (typeof AGENT_COLOUR_NAMES)[number];
export const AGENT_COLOURS: Readonly<Record<Scheme, Readonly<Record<AgentColourName, string>>>> = {
  dark: { amber: '#ffb454', teal: '#4fd1c5', violet: '#a78bfa', rose: '#fb7185', slate: '#94a3b8', sky: '#7dd3fc', mint: '#86efac' },
  light: { amber: '#b45309', teal: '#0f766e', violet: '#6d28d9', rose: '#be123c', slate: '#475569', sky: '#0369a1', mint: '#15803d' },
};
const AGENT_SURFACES = ['surface-0', 'surface-1', 'surface-2'] as const;
const worstContrast = (set: Readonly<Record<AgentColourName, string>>, tokens: Pick<Tokens, (typeof AGENT_SURFACES)[number]>) =>
  Math.min(...AGENT_COLOUR_NAMES.flatMap((n) => AGENT_SURFACES.map((s) => contrast(set[n], tokens[s]))));
export function agentColours(tokens: Pick<Tokens, (typeof AGENT_SURFACES)[number]>): Readonly<Record<AgentColourName, string>> {
  return worstContrast(AGENT_COLOURS.dark, tokens) >= worstContrast(AGENT_COLOURS.light, tokens) ? AGENT_COLOURS.dark : AGENT_COLOURS.light;
}

// ---- Contrast (WCAG 2.2) ------------------------------------------------------------------------------------------------------

function luminance(hex: string): number {
  const c = [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * (c[0] as number) + 0.7152 * (c[1] as number) + 0.0722 * (c[2] as number);
}
export function contrast(a: string, b: string): number {
  const x = luminance(a);
  const y = luminance(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

// The pairs that must stay readable. Text (and the accent, which links use) needs 4.5:1 on every surface (AA, 1.4.3); state
// colours mark shapes that always come with a word, so they need 3:1 (AA, 1.4.11).
const SURFACES = ['surface-0', 'surface-1', 'surface-2'] as const;
export const CONTRAST_PAIRS: readonly { fg: TokenName; bg: TokenName; min: number }[] = [
  ...(['text', 'text-muted', 'accent'] as const).flatMap((fg) => SURFACES.map((bg) => ({ fg, bg, min: 4.5 }))),
  { fg: 'on-accent', bg: 'accent', min: 4.5 },
  ...(['state-working', 'state-needs-you', 'state-finished', 'state-idle', 'state-unknown'] as const).flatMap((fg) => SURFACES.map((bg) => ({ fg, bg, min: 3 }))),
];

export interface ContrastIssue { fg: TokenName; bg: TokenName; ratio: number; min: number }
// Rounded down to one decimal so a shown 4.5 always passes.
export const shownRatio = (r: number) => Math.floor(r * 10) / 10;
export function contrastIssues(tokens: Tokens): ContrastIssue[] {
  return CONTRAST_PAIRS.map((p) => ({ ...p, ratio: contrast(tokens[p.fg], tokens[p.bg]) })).filter((p) => p.ratio < p.min);
}

// Text on the widget kit's soft state backgrounds (design/app.css `--tint-*`, ADR-0102), which are mixed from the theme's own colours
// (themes/tints.ts): each role's colour, ink and secondary text are words there, so 4.5:1. The danger role's colour is the fixed red,
// but its background is mixed from the theme's panels. A failing pair is a warning, not a refusal: these pairs came after themes were
// saved under the surface pairs alone, and a stored theme that is refused is dropped (#1021).
export const TINT_PAIRS: readonly { fg: TokenName | 'danger'; tint: TintRole; min: number }[] = TINT_ROLES.flatMap((tint) => {
  const own = tint === 'danger' ? 'danger' : ROLE_TOKEN[tint];
  return ([own, 'text', 'text-muted'] as const).map((fg) => ({ fg, tint, min: 4.5 }));
});
export interface TintIssue { fg: TokenName | 'danger'; tint: TintRole; ratio: number; min: number }
export function tintIssues(tokens: Tokens, scheme: Scheme): TintIssue[] {
  const bg = tints(tokens, scheme);
  const red = roleColours(tokens, scheme).danger;
  return TINT_PAIRS.map((p) => ({ ...p, ratio: contrast(p.fg === 'danger' ? red : tokens[p.fg], bg[p.tint]) })).filter((p) => p.ratio < p.min);
}

// More of the kit's colours, warned about the same way (#1054): the fixed red as words on each surface, its label, and an agent's initial (in
// `text`) on its badge, at 4.5:1; and each control indicator at 3:1 (ADR-0102 item 6, themes/tints.ts `INDICATORS`). An indicator
// pair that a refusal or a text warning already asks at least as much of is not checked twice (an accent below 3:1 on a surface is
// refused at 4.5:1; one on its own tint is a 4.5:1 warning), so a person sees each problem once.
export const KIT_PAIRS: readonly { fg: KitColour; bg: KitColour; min: number }[] = [
  ...SURFACES.map((bg) => ({ fg: 'danger' as const, bg, min: 4.5 })),
  { fg: 'on-danger', bg: 'danger', min: 4.5 }, // the label on the red: both fixed (tints.ts), so it never fails, but it is asked
  ...AGENT_COLOUR_NAMES.map((n) => ({ fg: 'text' as const, bg: `avatar-${n}` as const, min: 4.5 })),
  // The derived colours (derived.ts): words on the ground, an inset and the side column, and the ink on both ends of the brand.
  ...(['ground', 'inset', 'side'] as const).flatMap((bg) => (['text', 'text-muted'] as const).map((fg) => ({ fg, bg, min: 4.5 }))),
  { fg: 'on-brand', bg: 'brand-from', min: 4.5 },
  { fg: 'on-brand', bg: 'brand-to', min: 4.5 },
];
const pairKey = (fg: string, bg: string) => `${fg}/${bg}`;
// The most this module asks of a pair of kit colours: a refusal, a warning, or 0 for a pair it never checks.
const ASKED = new Map<string, number>();
const ask = (fg: string, bg: string, min: number) => ASKED.set(pairKey(fg, bg), Math.max(min, ASKED.get(pairKey(fg, bg)) ?? 0));
for (const p of CONTRAST_PAIRS) ask(p.fg, p.bg, p.min);
for (const p of TINT_PAIRS) ask(p.fg, `tint-${p.tint}`, p.min);
for (const p of KIT_PAIRS) ask(p.fg, p.bg, p.min);
// Each indicator pair once, for the first control that draws it, unless a stricter check above already covers it.
export const CONTROL_PAIRS: readonly { control: Control; fg: KitColour; bg: KitColour; min: number }[] = INDICATORS
  .flatMap((r) => r.bg.map((bg) => ({ control: r.control, fg: r.fg, bg, min: 3 })))
  .filter((p, i, all) => (ASKED.get(pairKey(p.fg, p.bg)) ?? 0) < p.min && all.findIndex((q) => q.fg === p.fg && q.bg === p.bg) === i);
for (const p of CONTROL_PAIRS) ask(p.fg, p.bg, p.min);
export const requiredContrast = (fg: KitColour, bg: KitColour): number => ASKED.get(pairKey(fg, bg)) ?? 0;

export interface KitIssue { fg: KitColour; bg: KitColour; ratio: number; min: number }
export interface ControlIssue extends KitIssue { control: Control }
// Every warning about a theme that its surface pairs accept, in the order the editor lists them.
export function themeWarnings(tokens: Tokens, scheme: Scheme): ThemeIssue[] {
  const c = kitPalette(tokens, scheme, agentColours(tokens));
  const at = <P extends { fg: KitColour; bg: KitColour; min: number }>(p: P) => ({ ...p, ratio: contrast(c[p.fg], c[p.bg]) });
  return [
    ...tintIssues(tokens, scheme).map((w): ThemeIssue => ({ code: 'tint-contrast', ...w })),
    ...KIT_PAIRS.map(at).filter((p) => p.ratio < p.min).map((w): ThemeIssue => ({ code: 'kit-contrast', ...w })),
    ...CONTROL_PAIRS.map(at).filter((p) => p.ratio < p.min).map((w): ThemeIssue => ({ code: 'control-contrast', ...w })),
  ];
}

// ---- Theme files --------------------------------------------------------------------------------------------------------------

// The file people import and export. Tokens it leaves out come from the default theme of its scheme.
export interface ThemeFile { 'agora-theme': typeof THEME_FORMAT; name: string; scheme: Scheme; tokens: Partial<Tokens> }

// Format 2 (file.ts) adds its own problems, and says which scheme a colour problem is in when a theme has both (`scheme`).
export type ThemeIssue = (
  | { code: 'json' | 'invalid' | 'newer' | 'name' | 'scheme' | 'no-look' }
  | { code: 'unknown-field'; field: string }
  | { code: 'unknown-token'; token: string }
  | { code: 'derived-token'; token: string; base: TokenName }
  | { code: 'moved-token'; field: string; token: string; to: 'shape' | 'text' | 'tokens' }
  | { code: 'bad-value'; token: TokenName }
  | { code: 'bad-field'; field: string; expect: FieldKind; min?: number; max?: number; values?: string }
  | { code: 'unsafe'; field: string }
  | { code: 'floor'; field: string; item: FloorItem }
  | { code: 'text-floor'; field: string; min: number }
  | { code: 'text-lifted'; from: string; to: string }
  | { code: 'inherits'; id: string }
  | ({ code: 'contrast' } & ContrastIssue)
  | ({ code: 'region-contrast' } & RegionIssue)
  | { code: 'terminal-contrast' | 'cursor-contrast' | 'selection-contrast'; ratio: number; min: number }
  | { code: 'too-large'; max: number }
  | { code: 'more'; count: number }
  | { code: 'ansi-contrast'; colour: AnsiName; ratio: number; min: number }
  | { code: 'syntax-contrast'; key: SyntaxKey; ratio: number; min: number }
  | ({ code: 'tint-contrast' } & TintIssue)
  | ({ code: 'kit-contrast' } & KitIssue)
  | ({ code: 'control-contrast' } & ControlIssue)
) & { scheme?: Scheme };
export type FieldKind = 'color' | 'size' | 'list' | 'font' | 'line-height' | 'switch' | 'group';
// A region's text, or a theme colour, on the region's surface.
export interface RegionIssue { region: RegionName; fg: 'region-text' | TokenName; ratio: number; min: number }
// `warnings` (only when there are some) are problems that do not refuse the theme (`themeWarnings`): text and controls that would be
// hard to see in the kit's colours.
export type ParsedTheme = { ok: true; name: string; scheme: Scheme; tokens: Tokens; warnings?: ThemeIssue[] } | { ok: false; issues: ThemeIssue[] };

const isObject = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
// Control and bidi characters never reach the screen in a name someone else wrote.
const cleanName = (v: unknown) => (typeof v === 'string' ? replaceHidden(replaceHidden(v, '').replace(/[\t\n]/g, ''), '').trim() : '');

// Reads a theme file. Every problem is reported (not just the first), so a person fixing a file sees them all at once.
export function parseTheme(value: unknown): ParsedTheme {
  if (!isObject(value)) return { ok: false, issues: [{ code: 'invalid' }] };
  const format = value['agora-theme'];
  if (typeof format !== 'number' || !Number.isInteger(format) || format < 1) return { ok: false, issues: [{ code: 'invalid' }] };
  if (format > THEME_FORMAT) return { ok: false, issues: [{ code: 'newer' }] };
  const issues: ThemeIssue[] = [];
  for (const k of Object.keys(value)) if (!['agora-theme', 'name', 'scheme', 'tokens'].includes(k)) issues.push({ code: 'unknown-field', field: cleanName(k).slice(0, 40) });
  const name = cleanName(value.name);
  if (name.length === 0 || name.length > MAX_NAME) issues.push({ code: 'name' });
  const scheme = value.scheme;
  if (scheme !== 'dark' && scheme !== 'light') return { ok: false, issues: [...issues, { code: 'scheme' }] };
  if (value.tokens !== undefined && !isObject(value.tokens)) return { ok: false, issues: [...issues, { code: 'invalid' }] };
  const tokens: Tokens = { ...baseTokens(scheme) };
  for (const [k, v] of Object.entries(value.tokens ?? {})) {
    if (Object.prototype.hasOwnProperty.call(DERIVED, k)) { issues.push({ code: 'derived-token', token: k, base: DERIVED[k] as TokenName }); continue; }
    if (!isTokenName(k)) { issues.push({ code: 'unknown-token', token: cleanName(k).slice(0, 40) }); continue; }
    const read = readValue(k, v);
    if (read === undefined) issues.push({ code: 'bad-value', token: k });
    else tokens[k] = read;
  }
  // Contrast is judged only on colours that were all readable: a bad value already says what is wrong.
  if (!issues.some((i) => i.code === 'bad-value')) for (const c of contrastIssues(tokens)) issues.push({ code: 'contrast', ...c });
  if (issues.length > 0) return { ok: false, issues: dedupe(issues) };
  const warnings = themeWarnings(tokens, scheme);
  return warnings.length > 0 ? { ok: true, name, scheme, tokens, warnings } : { ok: true, name, scheme, tokens };
}

function dedupe(issues: ThemeIssue[]): ThemeIssue[] {
  const seen = new Set<string>();
  return issues.filter((i) => { const k = JSON.stringify(i); if (seen.has(k)) return false; seen.add(k); return true; });
}

export function deserialiseTheme(text: string): ParsedTheme {
  let value: unknown;
  try { value = JSON.parse(text); } catch { return { ok: false, issues: [{ code: 'json' }] }; }
  return parseTheme(value);
}

// The file for a theme: every token written out, so it reads the same in a client whose defaults differ.
export function themeFile(theme: Pick<Theme, 'scheme' | 'tokens'>, name: string): ThemeFile {
  return { 'agora-theme': THEME_FORMAT, name, scheme: theme.scheme, tokens: { ...theme.tokens } };
}
export const serialiseTheme = (file: ThemeFile) => JSON.stringify(file, null, 2);

// ---- Applying -----------------------------------------------------------------------------------------------------------------

// The CSS variables a theme sets on the page. Sizes become rem so the browser's own text size still counts: the base text
// size is a scale on the root font size, the spacing a multiple of it (Tailwind's spacing and text utilities are in rem).
// `flat`: the chrome word `layout: flat`, and High contrast always (derived.ts).
export function cssVariables(theme: Pick<Theme, 'tokens'>, scheme: Scheme = 'dark', flat = false): Record<string, string> {
  const vars: Record<string, string> = {};
  for (const n of TOKEN_NAMES) vars[`--${n}`] = theme.tokens[n];
  for (const [n, v] of Object.entries(deriveColours(theme.tokens, scheme, flat))) vars[`--${n}`] = v;
  vars['--text-scale'] = String(pxOf(theme.tokens['text-16']) / 16);
  // The root already has the theme's size, times the browser's: said in px here, half of the window's words would stand still.
  vars['--text-16'] = '1rem';
  vars['--space-1'] = `${pxOf(theme.tokens['space-1']) / 16}rem`;
  for (const [n, v] of Object.entries(agentColours(theme.tokens))) vars[`--agent-${n}`] = v;
  return vars;
}

export interface StyleTarget {
  style: { setProperty(name: string, value: string): void; removeProperty(name: string): unknown };
  dataset: Record<string, string | undefined>;
}
// Every variable a theme can set beyond the format-1 tokens (look.ts), so a theme that leaves one out removes what the one before set.
const EXTRA_VARS = [
  ...REGIONS.flatMap((r) => REGION_PARTS.map((p) => regionVar(r, p))), ...TERMINAL_KEYS.map(terminalVar), ...TERMINAL_SIDE_VARS, ...SYNTAX_KEYS.map(syntaxVar),
  '--pane-gap', '--line-width', '--ui-weight', '--ui-line-height',
];
const CHROME_DATA = [...CHROME_NAMES.filter((n) => n !== 'pane-gap' && n !== 'line-width').map(chromeData), 'paneGaps', 'ligatures', 'lineHeight', 'weight', 'agentEntries'];
const setData = (root: StyleTarget, key: string, v: string | undefined) => { if (v === undefined) delete root.dataset[key]; else root.dataset[key] = v; };

// The variables and data attributes of one scheme of a theme beyond the format-1 tokens. Every value was checked when the theme was
// read (colours are #rrggbb, sizes whole pixels in a range); a list value is written as the list's own word, never the file's text.
export function extraVariables(theme: Pick<Theme, 'chrome' | 'text'>, look: LookExtras): Record<string, string> {
  const vars: Record<string, string> = {};
  for (const r of REGIONS) for (const p of REGION_PARTS) { const v = look.regions[r]?.[p]; if (v) vars[regionVar(r, p)] = v; }
  for (const k of TERMINAL_KEYS) { const v = look.terminal[k]; if (v) vars[terminalVar(k)] = v; }
  for (const k of SYNTAX_KEYS) { const v = look.syntax[k]; if (v) vars[syntaxVar(k)] = v; }
  const chrome = chromeOf(theme);
  const text = textOf(theme);
  if (chrome['pane-gap'] !== DEFAULT_CHROME['pane-gap']) vars['--pane-gap'] = `${chrome['pane-gap']}px`;
  if (chrome['line-width'] !== DEFAULT_CHROME['line-width']) vars['--line-width'] = `${chrome['line-width']}px`;
  if (text.weight !== DEFAULT_TEXT.weight) vars['--ui-weight'] = String(text.weight);
  if (text['line-height'] !== 'normal') vars['--ui-line-height'] = String(text['line-height']);
  return vars;
}
/** t-17934: every colour of a terminal drawn in `scheme` of `theme` while the window is in the other one. All of them, so nothing falls back to
 *  the window's: what the theme's palette leaves out is what that scheme's own window would draw (terminal/palette.ts). */
export function terminalVariables(theme: Pick<Theme, 'tokens' | 'scheme'> & Partial<Pick<Theme, 'looks'>>, scheme: Scheme): Record<string, string> {
  const look = looksOf(theme)[scheme] ?? { tokens: theme.tokens, ...noExtras() };
  const { tokens, terminal } = look;
  const vars: Record<string, string> = { '--terminal-accent': tokens.accent, '--terminal-line': tokens.border, '--terminal-muted': tokens['text-muted'] };
  const base: Partial<Record<TerminalKey, string>> = { background: tokens['surface-0'], foreground: tokens.text, cursor: tokens.accent, selection: tokens.accent };
  ANSI_NAMES.forEach((n, i) => { base[n] = ANSI[scheme][i]; });
  for (const k of TERMINAL_KEYS) vars[terminalVar(k)] = terminal[k] ?? base[k] ?? '';
  return vars;
}
export function chromeAttributes(theme: Pick<Theme, 'chrome' | 'text'>, look: LookExtras): Record<string, string> {
  const chrome = chromeOf(theme);
  const text = textOf(theme);
  const data: Record<string, string> = {};
  for (const n of CHROME_NAMES) {
    if (n === 'pane-gap' || n === 'line-width') continue;
    if (chrome[n] !== DEFAULT_CHROME[n]) data[chromeData(n)] = String(chrome[n]);
  }
  if (chrome['pane-gap'] > 0) data.paneGaps = 'on';
  if (!text.ligatures) data.ligatures = 'off';
  if (text['line-height'] !== 'normal') data.lineHeight = 'set';
  if (text.weight !== DEFAULT_TEXT.weight) data.weight = 'set';
  // The agent's entries have no box of their own until a theme colours one.
  const agent = look.regions['agent-entries'];
  if (agent?.surface || agent?.line) data.agentEntries = 'filled';
  return data;
}

// Marks `root` so no transition runs while a theme is applied, and lifts the mark two frames later (with no frames, as in tests, at
// once: nothing animates there).
function holdTransitions(root: StyleTarget) {
  const raf = typeof globalThis.requestAnimationFrame === 'function' ? globalThis.requestAnimationFrame.bind(globalThis) : undefined;
  if (!raf) return;
  root.dataset.themeSwitching = '';
  raf(() => raf(() => { delete root.dataset.themeSwitching; }));
}

// Dark and Light are design/tokens.css itself: for them the page's own rules are left to work (nothing set inline), so a script
// or the gallery that flips `data-theme` still sees both schemes. Any other theme sets its variables on the root, one by one.
// `scheme` is the one on screen; a theme without it shows its own first scheme.
export function applyTheme(root: StyleTarget, theme: Pick<Theme, 'tokens' | 'scheme'> & Partial<Pick<Theme, 'id' | 'builtIn' | 'looks' | 'chrome' | 'text'>>, scheme: Scheme = theme.scheme, corners: Corners = 'theme', terminal: Record<string, string> = {}) {
  const looks = looksOf(theme);
  const s: Scheme = looks[scheme] ? scheme : theme.scheme;
  const kept = looks[s] ?? { tokens: theme.tokens, ...noExtras() };
  // Order matters (t-16271): first `drawnTokens` treats the old 8/12/14/20 as "says nothing", then the person's corner choice goes on top.
  const shapeTokens = shapeRadii(corners);
  const drawn = drawnTokens(kept.tokens);
  const look = { ...kept, tokens: shapeTokens ? { ...drawn, ...shapeTokens } : drawn };
  const plain = !!theme.builtIn && theme.id === DEFAULT_THEME[s];
  // A change of scheme lands at once: the kit's rows, buttons and tabs fade their colours over 150 ms (`transition-colors`), which on a
  // theme change drew every row in the other scheme's ink for that moment (and a screenshot taken then caught it). Transitions are off
  // while the variables change and for two frames after (design/app.css `data-theme-switching`).
  if (root.dataset.theme && root.dataset.theme !== s) holdTransitions(root);
  // High contrast always draws the flat window, whatever a copy of it says (ADR-0113 amendment of 2026-12-20).
  const contrastTheme = theme.id === 'high-contrast';
  const flat = contrastTheme || chromeOf(theme).layout === 'flat';
  for (const [k, v] of Object.entries(cssVariables(look, s, flat))) {
    if (plain && !(shapeTokens && k.slice(2) in shapeTokens)) root.style.removeProperty(k);
    else root.style.setProperty(k, v);
  }
  // Check each project colour once per theme change. Keep the plain surface under words and icons that lose contrast.
  const tokens = look.tokens;
  const roles = roleColours(tokens, s);
  const colours = agentColours(tokens);
  for (const name of AGENT_COLOUR_NAMES) {
    const key = `--project-${name}-tint`;
    const colour = colours[name];
    const bg = mix(colour, TINT_STRENGTH[s], tokens['surface-1']);
    const readable = [tokens.text, tokens['text-muted'], roles.danger].every((fg) => contrast(fg, bg) >= 4.5)
      && [colour, roles.needs, roles.working, roles.finished].every((fg) => contrast(fg, bg) >= 3);
    if (readable) root.style.removeProperty(key);
    else root.style.setProperty(key, '0%');
  }
  const extra: Record<string, string> = { ...(plain ? {} : extraVariables(theme, look)), ...terminal };
  for (const k of EXTRA_VARS) {
    const v = extra[k];
    if (v === undefined) root.style.removeProperty(k);
    else root.style.setProperty(k, v);
  }
  const data = plain ? {} : chromeAttributes(theme, look);
  if (contrastTheme) { data[chromeData('layout')] = 'flat'; data[chromeData('glow')] = 'none'; }
  for (const k of CHROME_DATA) setData(root, k, data[k]);
  chooseIconSet(data.icons); // t-6699: a set other than `lines` is drawn once its chunk has loaded
  customTheme(root, tokens, s);
  root.dataset.theme = s; // the scheme's shadows, `color-scheme` and the terminal's palette follow it
}
