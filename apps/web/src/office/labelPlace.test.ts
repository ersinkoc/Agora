// t-5495: a building's tag never lies over its own building. Pure: the campus passes screen boxes (centre, width and height) and the
// building's projected rect; the tag goes above it, else beside it (right, then left), and never inside it.
import { describe, expect, it } from 'vitest';
import { meets, placeOffBody, type Rect } from './labelPlace';

const room = { top: 40, bottom: 860, left: 0, right: 1000 };
const tag = { w: 120, h: 40 };
const inside = (p: { x: number; y: number }, body: Rect) =>
  p.x + tag.w / 2 > body.l && p.x - tag.w / 2 < body.r && p.y + tag.h / 2 > body.t && p.y - tag.h / 2 < body.b;

describe('a tag beside its building (t-5495)', () => {
  it('sits right above the building when there is room, centred on its anchor', () => {
    const body = { l: 400, t: 300, r: 600, b: 500 };
    const p = placeOffBody(tag, body, 500, room, []);
    expect(p.x).toBe(500);
    expect(p.near).toBe(true);
    expect(p.y + tag.h / 2).toBeLessThanOrEqual(body.t);
    expect(inside(p, body)).toBe(false);
  });

  it('climbs over a tag placed already above it, never down onto the building', () => {
    const body = { l: 400, t: 300, r: 600, b: 500 };
    const first = placeOffBody(tag, body, 500, room, []);
    const second = placeOffBody(tag, body, 500, room, [{ ...first, ...tag }]);
    expect(second.y).toBeLessThan(first.y);
    expect(second.near).toBe(false);
    expect(inside(second, body)).toBe(false);
  });

  it('goes beside the building when the top of the stage leaves no room above it (Top view)', () => {
    const body = { l: 300, t: 50, r: 500, b: 400 };
    const p = placeOffBody(tag, body, 400, room, []);
    expect(p.x - tag.w / 2).toBeGreaterThanOrEqual(body.r);
    expect(p.near).toBe(false);
    expect(inside(p, body)).toBe(false);
    // At the stage's right edge it goes to the left instead.
    const edge = { l: 800, t: 50, r: 990, b: 400 };
    const q = placeOffBody(tag, edge, 900, room, []);
    expect(q.x + tag.w / 2).toBeLessThanOrEqual(edge.l);
    expect(inside(q, edge)).toBe(false);
  });

  it('slides a long machine name next to a waiting chip under the phone title', () => {
    const phone = { top: 198, bottom: 448, left: 0, right: 390 };
    const body = { l: 90, t: 262, r: 220, b: 340 };
    const chip = { x: 281, y: 243, w: 48, h: 44 };
    const name = { w: 208, h: 44 };
    const placed = placeOffBody(name, body, 156, phone, [chip]);
    expect(meets(chip, { ...placed, ...name })).toBe(false);
    expect(placed.y - name.h / 2).toBeGreaterThan(phone.top);
    expect(placed.y + name.h / 2).toBeLessThan(body.t);
    expect(placed.x - name.w / 2).toBeGreaterThan(phone.left);
  });

  it('separates three machine groups under a tall title even if the roof fills the stage', () => {
    const frame = { top: 113, left: 0, right: 900, bottom: 700 };
    const roof = { l: 0, r: 900, t: 120, b: 600 };
    const size = { w: 310, h: 44 };
    const first = { ...size, ...placeOffBody(size, roof, 350, frame, []) };
    const second = { ...size, ...placeOffBody(size, roof, 420, frame, [first]) };
    const third = { ...size, ...placeOffBody(size, roof, 510, frame, [first, second]) };
    expect(meets(first, second) || meets(first, third) || meets(second, third)).toBe(false);
    expect(third.y - size.h / 2).toBeGreaterThan(frame.top);
  });

  it('stays inside the stage, and off the building even when nothing else fits', () => {
    const body = { l: 0, t: 0, r: 1000, b: 860 };
    const p = placeOffBody(tag, body, 500, room, []);
    expect(p.y - tag.h / 2).toBeGreaterThanOrEqual(room.top);
    expect(p.x - tag.w / 2).toBeGreaterThanOrEqual(room.left);
    expect(p.x + tag.w / 2).toBeLessThanOrEqual(room.right);
  });
});
