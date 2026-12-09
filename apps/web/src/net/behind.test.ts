import { describe, expect, it } from 'vitest';
import { BEHIND_AFTER_MS, CAUGHT_UP_UNDER_MS, LAG_RESET, lagAnswered, lagSent, lagWaited } from './behind';

const trip = (behind: boolean, ms: number, counts = true) => lagAnswered(lagSent({ behind }, 1_000), 1_000 + ms, counts).behind;

describe('behind (t-5406)', () => {
  it('a quick answer is not behind, a slow one is', () => {
    expect(trip(false, 40)).toBe(false);
    expect(trip(false, BEHIND_AFTER_MS - 1)).toBe(false);
    expect(trip(false, BEHIND_AFTER_MS)).toBe(true);
  });

  it('a ping out long enough marks the window behind before its answer comes', () => {
    const out = lagSent(LAG_RESET, 1_000);
    expect(lagWaited(out, 1_000 + BEHIND_AFTER_MS - 1).behind).toBe(false);
    expect(lagWaited(out, 1_000 + BEHIND_AFTER_MS).behind).toBe(true);
    // Nothing out, nothing to wait for.
    expect(lagWaited(LAG_RESET, 1_000_000)).toBe(LAG_RESET);
  });

  it('catching up takes an answer well under the mark, so the mark does not flicker', () => {
    expect(trip(true, BEHIND_AFTER_MS - 1)).toBe(true);
    expect(trip(true, CAUGHT_UP_UNDER_MS)).toBe(true);
    expect(trip(true, CAUGHT_UP_UNDER_MS - 1)).toBe(false);
  });

  it('only the round trip counts: the clocks of this device and the hub never enter', () => {
    // A device whose clock is hours off measures the same trip.
    const skewed = 1_000 + 5 * 3_600_000;
    expect(lagAnswered(lagSent(LAG_RESET, skewed), skewed + 40).behind).toBe(false);
  });

  it('an answer while the page was hidden changes nothing, and clears the ping', () => {
    expect(trip(false, 60_000, false)).toBe(false);
    expect(trip(true, 10, false)).toBe(true);
    expect(lagAnswered(lagSent(LAG_RESET, 1), 99_999, false).sentAt).toBeUndefined();
  });

  it('an answer with no ping out (an older connection) changes nothing', () => {
    expect(lagAnswered({ behind: true }, 5)).toEqual({ behind: true });
  });
});
