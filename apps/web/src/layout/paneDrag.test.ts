import { describe, expect, it } from 'vitest';
import { DRAG_START_PX, frameAt, movesPanes, pastThreshold, placeIn, type Target } from './paneDrag';

const frame = (o: Partial<Target> = {}): Target => ({ left: 100, top: 50, width: 400, height: 300, tabs: false, strip: 0, stripAtEnd: false, rtl: false, ...o });

describe('a press becomes a drag', () => {
  it('only once the pointer has moved past the threshold', () => {
    const from = { x: 10, y: 10 };
    expect(pastThreshold(from, from)).toBe(false);
    expect(pastThreshold(from, { x: 12, y: 12 })).toBe(false);
    expect(pastThreshold(from, { x: 10 + DRAG_START_PX, y: 10 })).toBe(true);
    expect(pastThreshold(from, { x: 10, y: 10 - DRAG_START_PX - 1 })).toBe(true);
  });

  it('for a mouse or a pen, never for a finger', () => {
    expect(movesPanes('mouse')).toBe(true);
    expect(movesPanes('pen')).toBe(true);
    expect(movesPanes('touch')).toBe(false);
    expect(movesPanes('')).toBe(false);
  });
});

describe('the place the pointer means in a frame', () => {
  it('an edge puts the pane beside it, the middle makes it a tab', () => {
    const f = frame();
    expect(placeIn(f, 110, 200)).toBe('start');
    expect(placeIn(f, 490, 200)).toBe('end');
    expect(placeIn(f, 300, 60)).toBe('top');
    expect(placeIn(f, 300, 340)).toBe('bottom');
    expect(placeIn(f, 300, 200)).toBe('center');
  });

  it('mirrors start and end right to left', () => {
    const f = frame({ rtl: true });
    expect(placeIn(f, 110, 200)).toBe('end');
    expect(placeIn(f, 490, 200)).toBe('start');
  });

  it("over a group's tab strip, among its tabs, at the top or at the bottom where the theme puts it", () => {
    const top = frame({ tabs: true, strip: 32 });
    expect(placeIn(top, 110, 60)).toBe('center');
    expect(placeIn(top, 110, 90)).toBe('start');
    const bottom = frame({ tabs: true, strip: 32, stripAtEnd: true });
    expect(placeIn(bottom, 300, 340)).toBe('center');
    expect(placeIn(bottom, 300, 60)).toBe('top');
    // A frame that is no group has no strip to drop among.
    expect(placeIn(frame({ strip: 32 }), 300, 60)).toBe('top');
  });

  it('a frame of no size gives no division by zero', () => {
    expect(placeIn(frame({ width: 0, height: 0 }), 100, 50)).toBeTypeOf('string');
  });
});

describe('the frame under the pointer', () => {
  const host = { left: 10, top: 20, width: 1000, height: 500 };
  const frames = [{ key: 'a', rect: { x: 0, y: 0, w: 0.4, h: 1 } }, { key: 'b', rect: { x: 0.4, y: 0, w: 0.6, h: 0.5 } }, { key: 'c', rect: { x: 0.4, y: 0.5, w: 0.6, h: 0.5 } }];
  it('is found from the layout, start to end', () => {
    expect(frameAt(host, frames, 20, 30, false)?.frame.key).toBe('a');
    expect(frameAt(host, frames, 500, 30, false)).toMatchObject({ frame: { key: 'b' }, left: 410, top: 20, width: 600, height: 250 });
    expect(frameAt(host, frames, 500, 400, false)?.frame.key).toBe('c');
    expect(frameAt(host, frames, 5, 30, false)).toBeUndefined();
    expect(frameAt(host, frames, 500, 600, false)).toBeUndefined();
  });
  it('right to left, the first frame is on the right', () => {
    expect(frameAt(host, frames, 1000, 30, true)?.frame.key).toBe('a');
    expect(frameAt(host, frames, 20, 30, true)?.frame.key).toBe('b');
  });
});
