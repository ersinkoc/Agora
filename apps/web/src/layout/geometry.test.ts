import { describe, expect, it } from 'vitest';
import { type Divider, dragStep } from './geometry';

// A divider between two halves of a row that starts a fifth of the way in (as a nested split's second line would).
const d: Divider = { path: [], index: 1, direction: 'row', split: { x: 0, y: 0, w: 1, h: 1 }, start: 0.2, ratio: 0.4, next: 0.4 };

describe('dragStep (t-3287)', () => {
  it('steps from what the drag asked, so moves that come before the next drawing do not add up past the pointer', () => {
    // Three moves, all with the divider as last drawn (`d`, share 0.4): the shares asked for add up to where the pointer is.
    let asked = d.ratio;
    let total = 0;
    for (const pos of [0.65, 0.7, 0.75]) {
      const step = dragStep(d, asked, pos);
      total += step.delta;
      asked = step.asked;
    }
    expect(asked).toBeCloseTo(0.55);
    expect(d.ratio + total).toBeCloseTo(0.55);
    // A step taken each time from the drawing's share would have asked for 0.15 + 0.2 + 0.25 more: 1.0, past the pointer.
  });

  it('clamps as a resize does, so the pointer coming back from past a limit moves the line from that limit', () => {
    const past = dragStep(d, d.ratio, 0.99);
    expect(past.asked).toBeCloseTo(0.7); // 0.8 of the two shares, less the smallest share (0.1)
    const back = dragStep(d, past.asked, 0.8);
    expect(back.asked).toBeCloseTo(0.6);
    expect(back.delta).toBeCloseTo(-0.1);
    expect(dragStep(d, d.ratio, 0).asked).toBeCloseTo(0.1);
  });

  it('asks for no step (to rounding) when the pointer is where the line already is', () => {
    expect(dragStep(d, d.ratio, d.start + d.ratio).delta).toBeCloseTo(0);
  });
});
