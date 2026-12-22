// What a turn of the mouse wheel (or a two-finger swipe) does in a terminal, decided as a real terminal does. Pure: the renderer passes
// what the program asked for and the event, and does what this says.
//
//   Ctrl held (or a trackpad pinch)   the browser's own zoom; nothing reaches the terminal
//   mouse reporting on, plain wheel   the program gets the wheel as mouse buttons 4 and 5 (xterm sends them): one report a notch, and
//                                     for a trackpad one report for each row height the swipe covers
//   Shift held                        local history only (the alternate screen has none)
//   alternate screen, no mouse        arrow keys (xterm's alternateScroll, DEC mode 1007): `less` and `man` scroll with the wheel
//   otherwise                         the history scrolls
//
// A wheel notch moves three lines. A trackpad moves the lines its swipe covers: on the main screen xterm.js's own scroll bar scrolls
// it by its pixels, as before; elsewhere one line per row height, keeping the remainder so a slow swipe still moves.

export interface WheelEventLike {
  deltaY: number;
  /** Browsers turn Shift+wheel into a sideways scroll: `deltaY` is 0 and this carries the turn. */
  deltaX?: number;
  /** 0 pixels, 1 lines, 2 pages. */
  deltaMode: number;
  /** The legacy field: 120 per notch in Chromium's wheel; three times `deltaY` in Firefox and WebKit, where it says nothing more. */
  wheelDeltaY?: number;
  wheelDeltaX?: number;
  /** Milliseconds; events close together are one gesture. */
  timeStamp?: number;
  shiftKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
}

export interface WheelState {
  altScreen: boolean;
  /** The program asked for mouse reports (any of the modes 9, 1000, 1002, 1003). */
  mouse: boolean;
  rows: number;
  /** Pixel height of one row. */
  cellHeight: number;
}

export type WheelAction =
  /** Let the terminal's own handling run (the mouse report, or its scroll bar for a trackpad on the main screen). */
  | { kind: 'pass' }
  /** Not the terminal's: the browser does what it does with it (Ctrl+wheel and a pinch zoom the page). */
  | { kind: 'browser' }
  /** Do nothing. */
  | { kind: 'ignore' }
  /** Scroll the history by this many lines (negative: towards older lines). */
  | { kind: 'scroll'; lines: number }
  /** Send this many arrow keys. */
  | { kind: 'arrows'; count: number; up: boolean }
  /** Have the terminal send this many wheel reports to the program, at the pointer (the renderer hands xterm.js one line step each). */
  | { kind: 'reports'; count: number; up: boolean };

export const LINES_PER_NOTCH = 3;
/** Wheel events closer together than this are one gesture: a swipe and its momentum, or a wheel spun fast. */
export const GESTURE_GAP_MS = 200;
/** A step smaller than this is never a notch. */
const NOTCH_MIN_PX = 40;

// Chromium's wheel counts the legacy field in whole 120s, whatever the pixel size of its notch. Firefox and WebKit make it three times
// the pixels, for a wheel and a trackpad alike, so there it counts nothing.
function legacyNotches(e: WheelEventLike): number {
  const legacy = Math.abs(e.wheelDeltaY ?? 0);
  if (!legacy || Math.abs(legacy - 3 * Math.abs(e.deltaY)) < 1.5 || legacy % 120 !== 0) return 0;
  return legacy / 120;
}

// Tells a wheel's notches from a trackpad's pixels, in pixel mode, in any engine, without knowing a device's notch size. A trackpad's
// gesture starts with small steps and keeps going (momentum included) with steps of any size; a wheel turns in steps of one size (a
// multiple when the engine joins several). So: a big step after a pause is a notch, and its size is the notch's; within a gesture a step
// is a notch only after a notch and only as a whole multiple of that size; anything else, and everything after a trackpad's step in the
// same gesture, is pixels. Before, any step of 40 px or more was a notch, and a fast swipe in Firefox or WebKit jumped three lines at a
// time. Not driven by a real trackpad or wheel here: the browsers' synthetic wheel is a notch of 100 px.
export class NotchDetector {
  private last: number | undefined;
  private notch = false;
  private size = 0;

  /** How many notches this pixel-mode event is; 0 for a trackpad's pixels. */
  classify(e: WheelEventLike): number {
    const t = e.timeStamp;
    const pause = t === undefined || this.last === undefined || t - this.last > GESTURE_GAP_MS;
    if (t !== undefined) this.last = t;
    const px = Math.abs(e.deltaY);
    const legacy = legacyNotches(e);
    let n = 0;
    if ((px >= NOTCH_MIN_PX || legacy > 0) && (pause || this.notch)) {
      if (pause) { n = legacy || 1; this.size = px / n; }
      else {
        const r = px / this.size;
        n = legacy || (Math.round(r) >= 1 && Math.abs(r - Math.round(r)) < 0.05 ? Math.round(r) : 0);
      }
    }
    this.notch = n > 0;
    return n;
  }
}

export class Wheel {
  private carry = 0;
  private notches = new NotchDetector();

  decide(raw: WheelEventLike, s: WheelState): WheelAction {
    // Ctrl+wheel and a trackpad pinch (which browsers send as Ctrl+wheel) zoom, as everywhere else in the window.
    if (raw.ctrlKey) return { kind: 'browser' };
    // The alternate screen has no history. Keep even fractional Shift swipes out of the program's next arrow or report.
    if (raw.shiftKey && s.altScreen) return { kind: 'ignore' };
    // Shift+wheel can arrive sideways.
    const e = raw.shiftKey && raw.deltaY === 0 && raw.deltaX ? { ...raw, deltaY: raw.deltaX, wheelDeltaY: raw.wheelDeltaX } : raw;
    // A sideways swipe is not the terminal's to decide.
    if (e.deltaY === 0) return { kind: 'pass' };
    const n = e.deltaMode === 0 ? this.notches.classify(e) : 0;
    const mouseMode = s.mouse && !e.shiftKey;
    // A trackpad over the main screen: xterm.js's scroll bar scrolls it smoothly by its pixels.
    if (!mouseMode && !s.altScreen && !e.shiftKey && e.deltaMode === 0 && n === 0) return { kind: 'pass' };
    // A wheel notch is a whole step, independent of any previous trackpad remainder.
    if (n) this.carry = 0;
    const exact = e.deltaMode === 1 ? e.deltaY
      : e.deltaMode === 2 ? e.deltaY * s.rows
      : n ? Math.sign(e.deltaY) * n * LINES_PER_NOTCH
      : e.deltaY / Math.max(1, s.cellHeight);
    this.carry += exact;
    const whole = Math.trunc(this.carry);
    if (mouseMode) {
      // A notch, or a line or page step: the terminal's own report, one for the event, as xterm sends it.
      if (n || e.deltaMode !== 0) { this.carry -= whole; return { kind: 'pass' }; }
      // A trackpad: one report for each whole line of swipe, never more than a screen of them for one event, so it does not flood the
      // program. Handing xterm.js the event itself sent at most one report, and xterm.js shrinks a small pixel step to a third of it
      // besides: a slow swipe sent none, and a fast one of 17 rows sent 4 (t-395).
      if (whole === 0) return { kind: 'ignore' };
      this.carry -= whole;
      return { kind: 'reports', count: Math.min(Math.abs(whole), s.rows), up: whole < 0 };
    }
    if (whole === 0) return { kind: 'ignore' };
    this.carry -= whole;
    if (s.altScreen) {
      return { kind: 'arrows', count: Math.min(Math.abs(whole), s.rows), up: whole < 0 };
    }
    return { kind: 'scroll', lines: whole };
  }
}

// A vertical drag follows the finger. Only mouse reports share a frame budget across gestures.
export class TouchScroll {
  private last: number | undefined;
  private startX = 0;
  private startY = 0;
  private mouse?: boolean;
  private carry = 0;
  private sent = 0;

  start(y: number, x = 0, mouse?: boolean): void {
    this.startX = x;
    this.startY = this.last = y;
    this.carry = 0;
    this.mouse = mouse;
  }
  end(): void { this.last = undefined; }
  nextFrame(): void { this.sent = 0; }

  move(y: number, s: WheelState, x = 0): WheelAction {
    if (this.last === undefined) return { kind: 'ignore' };
    const delta = this.last - y;
    this.last = y;
    const previous = this.mouse;
    if (previous !== s.mouse) this.carry = 0;
    // Do not turn a drag begun in local history into input when the program takes the mouse.
    if (previous === false && s.mouse) return { kind: 'ignore' };
    this.mouse = s.mouse;
    if (s.mouse && Math.abs(x - this.startX) >= Math.abs(y - this.startY)) {
      this.carry = 0;
      return { kind: 'ignore' };
    }
    this.carry += delta;
    const rowHeight = Math.max(1, s.cellHeight);
    const whole = Math.trunc(this.carry / rowHeight);
    if (whole === 0) return { kind: 'ignore' };
    this.carry -= whole * rowHeight;
    if (s.mouse) {
      const count = Math.min(Math.abs(whole), s.rows - this.sent);
      if (count <= 0) return { kind: 'ignore' };
      this.sent += count;
      return { kind: 'reports', count, up: whole < 0 };
    }
    if (s.altScreen) return { kind: 'arrows', count: Math.min(Math.abs(whole), s.rows), up: whole < 0 };
    return { kind: 'scroll', lines: whole };
  }
}
