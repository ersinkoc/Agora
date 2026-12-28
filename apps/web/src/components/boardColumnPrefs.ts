// t-11729 (the maintainer, 2026-12-20: "the columns are very narrow and the cards cramped"): how wide each lane of a board is and whether
// it is folded, as the person left it, kept on this device per board and lane. A lane without a choice is 15rem wide, and an empty column,
// Blocked and Done start folded (a slim strip with its name and count), until the person unfolds it.
import { useCallback, useEffect, useState } from 'react';

export interface LanePref {
  /** Folded by the person (true) or unfolded by them (false); absent: folded only while the column is empty. */
  fold?: boolean;
  /** The width the person dragged it to, in CSS pixels; absent: the default. */
  width?: number;
}
type BoardPrefs = Readonly<Record<string, LanePref>>;

const KEY = 'agora.board.lanes.v1';
/** Boards kept: the ones used last, so the list cannot grow without end. */
export const BOARDS_KEPT = 40;
/** A lane's width without a choice, its least (240 px at 16 px, the board's pixel minimum) and its most, in rem (the page's own rem, so
 *  large text widens them too). */
export const LANE_REM = 15;
/** A board narrower than one column of this shows its columns as tabs: a single 15rem column beside a cut one reads worse than a tab. */
export const TABS_REM = 20;
export const LANE_MIN_REM = 15;
export const LANE_MAX_REM = 40;
/** One arrow key's step when the person widens a lane from the keyboard, in CSS pixels. */
export const LANE_STEP_PX = 32;

const storage = (): Storage | undefined => { try { return typeof localStorage === 'undefined' ? undefined : localStorage; } catch { return undefined; } };

/** Every board's lanes, as kept; anything malformed reads as no choice at all. */
function loadAll(): { order: string[]; boards: Record<string, BoardPrefs> } {
  try {
    const raw = JSON.parse(storage()?.getItem(KEY) ?? 'null') as unknown;
    if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return { order: [], boards: {} };
    const o = raw as { order?: unknown; boards?: unknown };
    const boards: Record<string, BoardPrefs> = {};
    const order = Array.isArray(o.order) ? o.order.filter((k): k is string => typeof k === 'string') : [];
    const given = o.boards && typeof o.boards === 'object' ? o.boards as Record<string, unknown> : {};
    for (const key of order) {
      const lanes = given[key];
      if (!lanes || typeof lanes !== 'object') continue;
      const kept: Record<string, LanePref> = {};
      for (const [lane, p] of Object.entries(lanes as Record<string, unknown>)) {
        if (!p || typeof p !== 'object') continue;
        const { fold, width } = p as { fold?: unknown; width?: unknown };
        const pref: LanePref = {};
        if (typeof fold === 'boolean') pref.fold = fold;
        if (typeof width === 'number' && Number.isFinite(width) && width > 0) pref.width = Math.round(width);
        if (pref.fold !== undefined || pref.width !== undefined) kept[lane] = pref;
      }
      boards[key] = kept;
    }
    return { order: order.filter((k) => k in boards), boards };
  } catch {
    return { order: [], boards: {} };
  }
}

export function loadLanePrefs(board: string): BoardPrefs {
  return loadAll().boards[board] ?? {};
}

export function saveLanePrefs(board: string, prefs: BoardPrefs): void {
  const all = loadAll();
  const order = [board, ...all.order.filter((k) => k !== board)].slice(0, BOARDS_KEPT);
  const boards: Record<string, BoardPrefs> = {};
  for (const key of order) boards[key] = key === board ? prefs : all.boards[key] ?? {};
  try { storage()?.setItem(KEY, JSON.stringify({ order, boards })); } catch { /* a full or refused store keeps the choice for this visit */ }
}

/** Whether a lane is drawn folded: the person's choice, else folded while it is an empty column. */
export const isFolded = (pref: LanePref | undefined, emptyColumn: boolean): boolean => pref?.fold ?? emptyColumn;

/** A width kept within the lane's least and most, for the page's rem. */
export function clampLaneWidth(px: number, rem: number): number {
  return Math.round(Math.min(LANE_MAX_REM * rem, Math.max(LANE_MIN_REM * rem, px)));
}

/** A board's lanes as the person left them, and a way to change one (undefined clears its choice). */
export function useLanePrefs(board: string): [BoardPrefs, (lane: string, pref: LanePref | undefined) => void] {
  const [prefs, setPrefs] = useState<BoardPrefs>(() => loadLanePrefs(board));
  useEffect(() => { setPrefs(loadLanePrefs(board)); }, [board]);
  const set = useCallback((lane: string, pref: LanePref | undefined) => {
    setPrefs((current) => {
      // From what is stored now, so another window's choice on another lane of this board is kept (F519015's shape); this window's
      // own copy only when nothing is stored for the board (a refused storage, or a board not changed before).
      const stored = loadAll().boards;
      const next: Record<string, LanePref> = { ...(board in stored ? stored[board] : current) };
      if (pref && (pref.fold !== undefined || pref.width !== undefined)) next[lane] = pref; else delete next[lane];
      saveLanePrefs(board, next);
      return next;
    });
  }, [board]);
  return [prefs, set];
}
