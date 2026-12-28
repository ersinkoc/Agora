// Shape (Corners and Room) as a choice of its own beside the chosen theme (t-16271, t-15766 slice 3).
// Stored separately in `localStorage` (`SHAPE_KEY`) and synced as an optional top-level `shape` key in `themes/sync.ts` so older hubs
// and windows keep it untouched and never lose the theme. No schema change.

export type Corners = 'theme' | 'sharp' | 'balanced' | 'round';
export type Room = 'theme' | 'compact' | 'roomy';

export type RadiusToken = 'radius-xs' | 'radius-s' | 'radius-m' | 'radius-l';
export type Radii = Record<RadiusToken, string>;

export interface ShapeChoice {
  corners: Corners;
  room: Room;
  /** Milliseconds since the Unix epoch when the person last changed either choice; 0 means never chosen. */
  at: number;
}

export const SHAPE_KEY = 'agora.theme.shape.v1';
export const DEFAULT_SHAPE: ShapeChoice = { corners: 'theme', room: 'theme', at: 0 };

const CORNER_VALUES: ReadonlySet<string> = new Set(['theme', 'sharp', 'balanced', 'round']);
const ROOM_VALUES: ReadonlySet<string> = new Set(['theme', 'compact', 'roomy']);

/** Radius presets (xs/s/m/l from the accepted t-15766 sheet). Apply *after* `drawnTokens(tokens)` so `round` is not treated as "says nothing". */
export const CORNER_RADII: Readonly<Record<Exclude<Corners, 'theme'>, Radii>> = {
  sharp: { 'radius-xs': '0px', 'radius-s': '2px', 'radius-m': '2px', 'radius-l': '3px' },
  balanced: { 'radius-xs': '4px', 'radius-s': '6px', 'radius-m': '8px', 'radius-l': '10px' },
  round: { 'radius-xs': '8px', 'radius-s': '12px', 'radius-m': '14px', 'radius-l': '20px' },
};

const isTime = (v: unknown): number => (typeof v === 'number' && Number.isSafeInteger(v) && v >= 0 ? v : 0);

/** Reads a `ShapeChoice` from parsed JSON (local storage or sync value). Anything malformed falls back to `DEFAULT_SHAPE`. Pure. */
export function readShapeChoice(raw: unknown): ShapeChoice {
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return { ...DEFAULT_SHAPE };
  const r = raw as Record<string, unknown>;
  const corners = typeof r.corners === 'string' && CORNER_VALUES.has(r.corners) ? (r.corners as Corners) : 'theme';
  const room = typeof r.room === 'string' && ROOM_VALUES.has(r.room) ? (r.room as Room) : 'theme';
  return { corners, room, at: isTime(r.at) };
}

/** Reads a remote sync `shape` entry strictly: returns `undefined` when absent or malformed so an invalid entry never overwrites a choice. */
export function readRemoteShape(raw: unknown): ShapeChoice | undefined {
  if (typeof raw !== 'object' || raw === null || Array.isArray(raw)) return undefined;
  const r = raw as Record<string, unknown>;
  if (typeof r.corners !== 'string' || !CORNER_VALUES.has(r.corners)) return undefined;
  if (typeof r.room !== 'string' || !ROOM_VALUES.has(r.room)) return undefined;
  return { corners: r.corners as Corners, room: r.room as Room, at: isTime(r.at) };
}

/** Radii for a corner preset, or `undefined` when following the theme's own shape. Pure. */
export function shapeRadii(corners: Corners): Radii | undefined {
  return corners === 'theme' ? undefined : CORNER_RADII[corners];
}

/** Effective radii to apply: the chosen corner preset, or the theme's own radii when `corners === 'theme'`. Pure. */
export function resolveRadii(corners: Corners, themeRadii: Radii): Radii {
  const preset = shapeRadii(corners);
  return preset ? { ...preset } : { ...themeRadii };
}

/** Value for `document.documentElement.dataset.density`: `'roomy'` when roomy, `'compact'` when compact, `undefined` when following the theme. Pure. */
export function roomAttr(room: Room): 'compact' | 'roomy' | undefined {
  return room === 'theme' ? undefined : room;
}

/** Merges a local and remote shape choice: the newer timestamp wins; on a tie the remote (hub) wins. Pure. */
export function mergeShape(local: ShapeChoice, remote: ShapeChoice | undefined): { choice: ShapeChoice; fromRemote: boolean } {
  if (remote && remote.at >= local.at) {
    return { choice: { corners: remote.corners, room: remote.room, at: remote.at }, fromRemote: true };
  }
  return { choice: { corners: local.corners, room: local.room, at: local.at }, fromRemote: false };
}

/** Canonical JSON shape entry for syncing. Pure. */
export function writeShapeSync(choice: ShapeChoice): { corners: Corners; room: Room; at: number } {
  return { corners: choice.corners, room: choice.room, at: choice.at };
}
