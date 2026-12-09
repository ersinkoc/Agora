// t-5406: whether this window is behind what the hub sends it, from its own ping's round trip. The hub answers a ping at once, but on
// the same connection: the answer arrives only after everything already queued for this window (the hub's socket buffer, this
// device's, and what the page has yet to read). So the round trip is how stale the board is, with no clock to compare and no false
// mark when a machine that comes back sends its buffered events (their times are the machine's, and old by design).
// The 30 s drop of a window that falls too far behind (docs/design/performance.md, t-5189 and t-5252) stays the hard bound.

/** A ping unanswered this long, or a round trip this long, marks the window behind. */
export const BEHIND_AFTER_MS = 3_000;
/** A behind window is caught up again once a round trip comes back under this. */
export const CAUGHT_UP_UNDER_MS = 1_500;
/** The gap between one answer and the next ping, while the page is shown. */
export const LAG_PROBE_GAP_MS = 2_000;
/** A check that fires this much later than set was held up by a sleep (a laptop's lid, a frozen tab): that ping measures nothing. */
export const LAG_SLEPT_MS = 10_000;

export interface Lag {
  readonly behind: boolean;
  /** When the ping now in flight was sent (this device's clock), if one is. */
  readonly sentAt?: number;
}

export const LAG_RESET: Lag = Object.freeze({ behind: false });

export function lagSent(l: Lag, now: number): Lag {
  return { behind: l.behind, sentAt: now };
}

/** The answer came. `counts` is false when the page was hidden meanwhile: its timers and reads may have been held back. */
export function lagAnswered(l: Lag, now: number, counts = true): Lag {
  if (l.sentAt === undefined || !counts) return { behind: l.behind };
  const trip = now - l.sentAt;
  return { behind: l.behind ? trip >= CAUGHT_UP_UNDER_MS : trip >= BEHIND_AFTER_MS };
}

/** Time passes with the ping still out: long enough, and the window is behind before the answer even comes. */
export function lagWaited(l: Lag, now: number): Lag {
  return l.sentAt !== undefined && now - l.sentAt >= BEHIND_AFTER_MS && !l.behind ? { behind: true, sentAt: l.sentAt } : l;
}
