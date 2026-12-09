// t-3078: a pane is moved by pointer events (press, move, release), not HTML5 drag and drop. The desktop app's native drop handler,
// which hands the page a dropped file's path, stops HTML5 drag and drop inside the page on Windows (t-2849, measured on WHITE); with
// pointer events the two no longer meet, so the handler stays on everywhere. This file is the pure part: when a press becomes a drag,
// and which place inside a frame the pointer means. Workspace.tsx reads the screen and dispatches.
import type { Place } from './engine';
import { dropPlace } from './geometry';

/** How far (CSS px) the pointer moves, button held, before a press on a tab or a pane's name becomes a drag: less is a click. */
export const DRAG_START_PX = 4;

/** Whether the pointer at `now` is far enough from where it was pressed (`from`) for a drag. */
export function pastThreshold(from: { x: number; y: number }, now: { x: number; y: number }, px = DRAG_START_PX): boolean {
  return Math.hypot(now.x - from.x, now.y - from.y) >= px;
}

/** Which pointers move panes: a mouse and a pen. A finger scrolls a tab strip, as it did when only HTML5 dragging moved panes. */
export function movesPanes(pointerType: string): boolean {
  return pointerType === 'mouse' || pointerType === 'pen';
}

/** A frame's drop target on screen, and how it is drawn. */
export interface Target {
  /** Its box (`getBoundingClientRect`). */
  left: number;
  top: number;
  width: number;
  height: number;
  /** A tab group: the strip of tabs at its top (or bottom) puts the pane among its tabs. */
  tabs: boolean;
  /** The strip's height (CSS px); 0 without one. */
  strip: number;
  /** The theme draws the tab strip at the bottom. */
  stripAtEnd: boolean;
  /** Right to left: start and end swap. */
  rtl: boolean;
}

/** The place the pointer at (`x`, `y`) means in `t`: over a group's tab strip, among its tabs (`center`); else an edge puts the pane
 * beside the frame and the middle makes it a tab there (`dropPlace`). */
export function placeIn(t: Target, x: number, y: number): Place {
  if (t.tabs && (t.stripAtEnd ? t.top + t.height - y : y - t.top) < t.strip) return 'center';
  const fx = (x - t.left) / Math.max(1, t.width);
  return dropPlace(t.rtl ? 1 - fx : fx, (y - t.top) / Math.max(1, t.height));
}

/** The pane a drop acts on. At an edge of the source group, the anchor must survive removing the dragged tab. */
export function dropTarget(panes: readonly { id: string }[], active: number, dragged: string, place: Place, tab?: string): string | undefined {
  const front = panes[active]?.id;
  if (place === 'center') {
    const target = tab ?? front;
    return target === dragged ? undefined : target;
  }
  return front === dragged ? panes.find((pane) => pane.id !== dragged)?.id : front;
}

/** A frame of the layout: its key and its box as fractions of the workspace (`geometry.ts`, `Rect`, logical: `x` from the start). */
export interface FrameBox { key: string; rect: { x: number; y: number; w: number; h: number } }

/** The frame under (`x`, `y`) in a workspace drawn at `host` (CSS px), and its box on screen; `rtl` reads `x` from the right, as the
 * layout draws it. Taken from the layout itself, never from the drop targets drawn over it, which a fast move can outrun. */
export function frameAt<F extends FrameBox>(host: { left: number; top: number; width: number; height: number }, frames: readonly F[], x: number, y: number, rtl: boolean): { frame: F; left: number; top: number; width: number; height: number } | undefined {
  for (const frame of frames) {
    const { rect } = frame;
    const width = rect.w * host.width;
    const height = rect.h * host.height;
    const left = host.left + (rtl ? 1 - rect.x - rect.w : rect.x) * host.width;
    const top = host.top + rect.y * host.height;
    if (x >= left && x < left + width && y >= top && y < top + height) return { frame, left, top, width, height };
  }
  return undefined;
}
