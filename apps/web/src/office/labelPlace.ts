// Where the campus puts a tag on the stage (t-5495). Pure: the scene passes screen boxes in CSS px, so each rule is tested apart.

/** A tag's box: its centre, width and height. */
export interface Box { x: number; y: number; w: number; h: number }
/** A building's rect on the stage: left, top, right and bottom edges. */
export interface Rect { l: number; t: number; r: number; b: number }
/** The part of the stage a tag may use: inside the bars that cover the canvas. */
export interface Room { top: number; bottom: number; left: number; right: number }

export const LABEL_GAP = 6;
/** Kept between a tag and the stage's edge. */
const EDGE = 4;
const SIDES = [1, -1] as const;

/** Whether two placed tags lie over each other or come closer than LABEL_GAP. */
export function meets(o: Box, l: Box): boolean {
  return Math.abs(o.x - l.x) * 2 < o.w + l.w + 2 * LABEL_GAP && Math.abs(o.y - l.y) * 2 < o.h + l.h + 2 * LABEL_GAP;
}

/**
 * Where a building's tag goes so it never lies over its own building: right above it, centred on its anchor and climbing over tags
 * placed already; when the top of the stage leaves no room there (Top view, a close camera), beside it, right then left, from its top
 * edge down past the tags placed there. When nothing fits off the building, above it, held at the top of the stage. `near` says the
 * tag stands right over its anchor, where it needs no leader line.
 */
export function placeOffBody(size: { w: number; h: number }, body: Rect, anchorX: number, room: Room, placed: readonly Box[]): { x: number; y: number; near: boolean } {
  const hw = size.w / 2;
  const hh = size.h / 2;
  const low = room.left + hw + EDGE;
  const x = Math.min(Math.max(anchorX, low), Math.max(low, room.right - hw - EDGE));
  const hit = (cx: number, cy: number) => placed.find((o) => meets(o, { x: cx, y: cy, w: size.w, h: size.h }));
  let y = body.t - hh - LABEL_GAP;
  for (let step = 0; step < 8 && y - hh >= room.top + EDGE; step++) {
    const o = hit(x, y);
    if (!o) return { x, y, near: step === 0 && x === anchorX };
    // On a phone two long names and a request often share the strip of sky below the title.
    // Slide along the roof before dropping down the side when climbing would hit the title.
    const above = o.y - (o.h + size.h) / 2 - LABEL_GAP;
    if (above - hh < room.top + EDGE) {
      for (const side of SIDES) {
        const next = o.x + side * ((o.w + size.w) / 2 + LABEL_GAP);
        if (next >= low && next + hw <= room.right - EDGE && !hit(next, y)) return { x: next, y, near: false };
      }
    }
    y = above;
  }
  for (const side of SIDES) {
    const bx = side > 0 ? body.r + hw + LABEL_GAP : body.l - hw - LABEL_GAP;
    if (bx - hw < room.left + EDGE || bx + hw > room.right - EDGE) continue;
    let by = Math.max(body.t + hh, room.top + hh + EDGE);
    for (let step = 0; step < 8 && by + hh <= room.bottom - EDGE; step++) {
      const o = hit(bx, by);
      if (!o) return { x: bx, y: by, near: false };
      by = o.y + (o.h + size.h) / 2 + LABEL_GAP;
    }
  }
  // The title can leave no strip of sky above a wide, close building. At the top edge
  // try the gaps beside the other labels before stacking down over the roof.
  y = Math.max(body.t - hh - LABEL_GAP, room.top + hh + EDGE);
  for (let step = 0; step < 8; step++) {
    const o = hit(x, y);
    if (!o) break;
    for (const side of SIDES) {
      const next = o.x + side * ((o.w + size.w) / 2 + LABEL_GAP);
      if (next >= low && next + hw <= room.right - EDGE && !hit(next, y)) return { x: next, y, near: false };
    }
    const below = o.y + (o.h + size.h) / 2 + LABEL_GAP;
    if (below + hh > room.bottom - EDGE) break;
    y = below;
  }
  return { x, y, near: false };
}
