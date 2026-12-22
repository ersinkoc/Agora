import { describe, expect, it } from 'vitest';
import { NotchDetector, Wheel, type WheelAction, type WheelEventLike, type WheelState } from './wheel';

const state = (o: Partial<WheelState> = {}): WheelState => ({ altScreen: false, mouse: false, rows: 24, cellHeight: 18, ...o });
// A notch as Playwright's wheel(0, 100) gives it in Chromium; `pad` a trackpad step as Firefox and WebKit report one (the legacy field
// three times the pixels). Without a time stamp, every event follows a pause.
const notch = (dir: 1 | -1, o: Partial<WheelEventLike> = {}): WheelEventLike => ({ deltaY: 100 * dir, deltaMode: 0, wheelDeltaY: -120 * dir, shiftKey: false, ctrlKey: false, altKey: false, ...o });
const pad = (dy: number, o: Partial<WheelEventLike> = {}): WheelEventLike => ({ deltaY: dy, deltaMode: 0, wheelDeltaY: -dy * 3, shiftKey: false, ctrlKey: false, altKey: false, ...o });
const total = (as: WheelAction[]) => as.reduce((n, a) => n + (a.kind === 'scroll' ? a.lines : a.kind === 'arrows' ? (a.up ? -a.count : a.count) : 0), 0);

it('counts a Chromium wheel notch by its legacy field, whatever its pixel size', () => {
  const small = (dir: 1 | -1): WheelEventLike => ({
    deltaY: 16 * dir, deltaMode: 0, wheelDeltaY: -120 * dir,
    shiftKey: false, ctrlKey: false, altKey: false, timeStamp: 1000,
  });
  expect(new NotchDetector().classify(small(1)), 'small Chromium notch').toBe(1);
  expect(new Wheel().decide(small(1), state()), 'small Chromium notch scroll').toEqual({ kind: 'scroll', lines: 3 });
  expect(new Wheel().decide(small(-1), state()), 'small Chromium notch up').toEqual({ kind: 'scroll', lines: -3 });
});
// A gesture: these steps 16 ms apart, starting at `t0`.
const gesture = (steps: number[], t0 = 1000, make = pad) => steps.map((dy, i) => make(dy, { timeStamp: t0 + i * 16 }));

describe('the wheel in a terminal', () => {
  it('scrolls the history three lines per notch', () => {
    const w = new Wheel();
    expect(w.decide(notch(-1), state())).toEqual({ kind: 'scroll', lines: -3 });
    expect(w.decide(notch(1), state())).toEqual({ kind: 'scroll', lines: 3 });
  });

  it('leaves a trackpad over the main screen to the terminal own scroll bar, which scrolls it by its pixels', () => {
    const w = new Wheel();
    for (const e of gesture([3, 8, 20, 60, 110, 70, 30, 9, 2])) expect(w.decide(e, state())).toEqual({ kind: 'pass' });
  });

  it('moves a trackpad on the alternate screen by the lines its swipe covers and keeps the remainder', () => {
    const w = new Wheel();
    // 18 px rows: ten steps of 5 px are 50 px, two lines and 14 px left over.
    expect(total(gesture(Array(10).fill(-5)).map((e) => w.decide(e, state({ altScreen: true }))))).toBe(-2);
    expect(w.decide(pad(-5, { timeStamp: 1160 }), state({ altScreen: true }))).toEqual({ kind: 'arrows', count: 1, up: true });
  });

  it('keeps a fast swipe in pixels: big steps inside a trackpad gesture, and its momentum, are not notches', () => {
    // A fast swipe in Firefox or WebKit: small steps, then steps of 40 px and more, then momentum. One line per 18 px, in every step.
    const steps = [4, 12, 30, 64, 118, 140, 96, 70, 51, 40, 22, 9, 3];
    const w = new Wheel();
    expect(total(gesture(steps).map((e) => w.decide(e, state({ altScreen: true }))))).toBe(Math.trunc(steps.reduce((a, b) => a + b) / 18));
    const d = new NotchDetector();
    expect(gesture(steps).map((e) => d.classify(e))).toEqual(steps.map(() => 0));
  });

  it('counts a wheel spun fast as notches of the size its first step had, in every engine', () => {
    const d = new NotchDetector();
    // Firefox or WebKit, a 57 px notch: five steps 16 ms apart, one of them two notches joined.
    expect(gesture([57, 57, 114, 57, 57]).map((e) => d.classify(e))).toEqual([1, 1, 2, 1, 1]);
    // A step that is not a whole number of notches ends the run: a trackpad from there on.
    expect(gesture([57, 57, 80, 57], 5000).map((e) => d.classify(e))).toEqual([1, 1, 0, 0]);
    // After a pause it may be a notch again.
    expect(d.classify(pad(57, { timeStamp: 6000 }))).toBe(1);
    // Chromium: its legacy field counts whatever the pixels (a 53 px notch, two joined).
    expect(gesture([53, 106], 7000, (dy, o) => notch(1, { deltaY: dy, wheelDeltaY: -120 * Math.round(dy / 53), ...o })).map((e) => d.classify(e))).toEqual([1, 2]);
  });

  it('is pixels when the gesture started small, also if a later step is a multiple of 120 in the legacy field', () => {
    const d = new NotchDetector();
    expect(gesture([10, 100], 1000, (dy, o) => pad(dy, { wheelDeltaY: -120 * Math.round(dy / 100), ...o })).map((e) => d.classify(e))).toEqual([0, 0]);
  });

  it('counts a line-mode wheel (Firefox) and a page-mode one', () => {
    expect(new Wheel().decide({ ...notch(1), deltaMode: 1, deltaY: 3 }, state())).toEqual({ kind: 'scroll', lines: 3 });
    expect(new Wheel().decide({ ...notch(1), deltaMode: 2, deltaY: 1 }, state({ rows: 30 }))).toEqual({ kind: 'scroll', lines: 30 });
  });

  it('gives the wheel to a program that asked for mouse reports', () => {
    expect(new Wheel().decide(notch(-1), state({ mouse: true }))).toEqual({ kind: 'pass' });
    expect(new Wheel().decide(notch(-1), state({ mouse: true, altScreen: true }))).toEqual({ kind: 'pass' });
  });

  it('does not flood a program with a trackpad swipe: one report per line covered', () => {
    const w = new Wheel();
    const as = gesture(Array(6).fill(-6)).map((e) => w.decide(e, state({ mouse: true })));
    // 6 px events, 18 px rows: every third event completes a line, and that line is one report.
    const one = { kind: 'reports', count: 1, up: true };
    expect(as).toEqual([{ kind: 'ignore' }, { kind: 'ignore' }, one, { kind: 'ignore' }, { kind: 'ignore' }, one]);
  });

  // The swipes a Mac trackpad sends (t-395, measured in the desktop app): 16 px rows.
  const reports = (as: WheelAction[]) => as.reduce((n, a) => n + (a.kind === 'reports' ? (a.up ? -a.count : a.count) : 0), 0);
  it.each([
    ['slow', [1, 2, 3, 4, 4, 4, 3, 2, 1], 1],
    ['medium', [3, 6, 10, 14, 14, 10, 6, 3], 4],
    ['fast', [8, 25, 50, 70, 60, 40, 20], 17],
  ])('sends a program with the mouse one report per row height of a %s swipe', (_name, steps, lines) => {
    for (const [dir, altScreen] of [[1, false], [-1, false], [1, true], [-1, true]] as const) {
      const w = new Wheel();
      const as = gesture(steps.map((d) => d * dir)).map((e) => w.decide(e, state({ mouse: true, altScreen, cellHeight: 16 })));
      expect(reports(as)).toBe(lines * dir);
      // Only reports or nothing: never arrows or the history while the program has the mouse.
      expect(as.every((a) => a.kind === 'reports' || a.kind === 'ignore')).toBe(true);
    }
  });

  it('sends at most a screen of reports for one event, however large', () => {
    const w = new Wheel();
    const s = state({ mouse: true, rows: 24 });
    // A huge step inside a trackpad's gesture (a huge one after a pause would be a notch: one report, left to the terminal).
    expect(w.decide(pad(-2, { timeStamp: 1000 }), s)).toEqual({ kind: 'ignore' });
    expect(w.decide(pad(-1_000_000, { timeStamp: 1016 }), s)).toEqual({ kind: 'reports', count: 24, up: true });
    // The rest is not kept for later: the next small step sends nothing.
    expect(w.decide(pad(-1, { timeStamp: 1032 }), s)).toEqual({ kind: 'ignore' });
  });

  it('leaves a notch and a line or page step to the terminal, one report each, with the mouse on', () => {
    expect(new Wheel().decide(notch(1), state({ mouse: true }))).toEqual({ kind: 'pass' });
    expect(new Wheel().decide(pad(3, { deltaMode: 1 }), state({ mouse: true }))).toEqual({ kind: 'pass' });
    expect(new Wheel().decide(pad(1, { deltaMode: 2 }), state({ mouse: true }))).toEqual({ kind: 'pass' });
  });

  it('scrolls the window own history with Shift even when the program has the mouse', () => {
    expect(new Wheel().decide(notch(-1, { shiftKey: true }), state({ mouse: true }))).toEqual({ kind: 'scroll', lines: -3 });
    // The alternate screen has no history: Shift+wheel does nothing there.
    expect(new Wheel().decide(notch(-1, { shiftKey: true }), state({ mouse: true, altScreen: true }))).toEqual({ kind: 'ignore' });
  });

  it('keeps Shift+wheel local on the alternate screen even without mouse reporting', () => {
    const alt = state({ altScreen: true });
    const w = new Wheel();
    expect(w.decide(notch(-1, { shiftKey: true }), alt)).toEqual({ kind: 'ignore' });
    expect(w.decide(pad(15, { shiftKey: true }), alt)).toEqual({ kind: 'ignore' });
    expect(w.decide(pad(5), alt)).toEqual({ kind: 'ignore' });
    expect(w.decide(notch(1), alt)).toEqual({ kind: 'arrows', count: 3, up: false });
  });

  it('takes Shift+wheel as browsers send it, sideways', () => {
    const sideways = (dir: 1 | -1, o: Partial<WheelEventLike> = {}) => notch(dir, { deltaY: 0, wheelDeltaY: 0, deltaX: 100 * dir, wheelDeltaX: -120 * dir, shiftKey: true, ...o });
    expect(new Wheel().decide(sideways(-1), state())).toEqual({ kind: 'scroll', lines: -3 });
    expect(new Wheel().decide(sideways(1), state({ mouse: true }))).toEqual({ kind: 'scroll', lines: 3 });
    // Without Shift a sideways swipe is not the terminal's.
    expect(new Wheel().decide(sideways(1, { shiftKey: false }), state())).toEqual({ kind: 'pass' });
  });

  it('leaves Ctrl+wheel and a pinch to the browser (zoom), whatever the program asked for', () => {
    for (const s of [state(), state({ mouse: true }), state({ altScreen: true })]) {
      expect(new Wheel().decide(notch(1, { ctrlKey: true }), s)).toEqual({ kind: 'browser' });
      expect(new Wheel().decide(pad(2.5, { ctrlKey: true }), s)).toEqual({ kind: 'browser' });
    }
  });

  it('turns the wheel into arrow keys on the alternate screen when the program has no mouse (mode 1007)', () => {
    expect(new Wheel().decide(notch(-1), state({ altScreen: true }))).toEqual({ kind: 'arrows', count: 3, up: true });
    expect(new Wheel().decide(notch(1), state({ altScreen: true }))).toEqual({ kind: 'arrows', count: 3, up: false });
    // Never more arrows than rows, so a fast fling cannot flood a program.
    expect(new Wheel().decide({ ...notch(1), deltaMode: 2, deltaY: 5 }, state({ altScreen: true, rows: 10 }))).toEqual({ kind: 'arrows', count: 10, up: false });
  });

  // One notch as each engine reports it (recorded in Chromium, Firefox and WebKit with Playwright 1.63: synthetic, a real device may
  // differ): Chromium counts the legacy field in 120s, Firefox and WebKit make it three times the pixels.
  const engines: [string, WheelEventLike][] = [
    ['Chromium', notch(1)],
    ['Firefox', notch(1, { wheelDeltaY: -300 })],
    ['WebKit', notch(1, { wheelDeltaY: -300 })],
    ['Firefox, line mode', notch(1, { deltaMode: 1, deltaY: 3, wheelDeltaY: -9 })],
  ];
  it.each(engines)('counts one %s notch as three lines, three arrows and one mouse report', (_name, down) => {
    const up = { ...down, deltaY: -down.deltaY, wheelDeltaY: -(down.wheelDeltaY ?? 0) };
    const w = new Wheel();
    expect(w.decide(up, state())).toEqual({ kind: 'scroll', lines: -3 });
    expect(w.decide(down, state())).toEqual({ kind: 'scroll', lines: 3 });
    // Notches 30 ms apart stay at three each: nothing is carried over to make a fourth.
    const alt = new Wheel();
    for (let i = 0; i < 4; i++) expect(alt.decide({ ...up, timeStamp: 1000 + 30 * i }, state({ altScreen: true }))).toEqual({ kind: 'arrows', count: 3, up: true });
    expect(alt.decide(down, state({ altScreen: true }))).toEqual({ kind: 'arrows', count: 3, up: false });
    expect(new Wheel().decide(up, state({ mouse: true }))).toEqual({ kind: 'pass' });
  });

  it('leaves an event that moves nothing up or down to the terminal', () => {
    expect(new Wheel().decide(pad(0, { shiftKey: true }), state())).toEqual({ kind: 'pass' });
  });
});

import { TouchScroll } from './wheel';

describe('a finger dragging over the terminal', () => {
  it('moves the history one line per row height, the content following the finger', () => {
    const t = new TouchScroll();
    t.start(300);
    expect(t.move(282, state())).toEqual({ kind: 'scroll', lines: 1 }); // finger up 18 px: newer lines
    expect(t.move(260, state())).toEqual({ kind: 'scroll', lines: 1 });
    expect(t.move(258, state())).toEqual({ kind: 'ignore' }); // 4 px more, plus 4 left over: not a line yet
    expect(t.move(300, state())).toEqual({ kind: 'scroll', lines: -2 }); // finger down: older lines
  });
  it('sends arrows on the alternate screen and drops the step when mouse mode changes', () => {
    const t = new TouchScroll();
    t.start(300);
    expect(t.move(246, state({ altScreen: true }))).toEqual({ kind: 'arrows', count: 3, up: false });
    expect(t.move(300, state({ altScreen: true }))).toEqual({ kind: 'arrows', count: 3, up: true });
    expect(t.move(100, state({ mouse: true }))).toEqual({ kind: 'ignore' });
  });
  it('keeps a local drag local when the program takes the mouse, even before the first move', () => {
    const t = new TouchScroll();
    t.start(100, 30, false);
    expect(t.move(145, state({ mouse: true }), 30)).toEqual({ kind: 'ignore' });
    expect(t.move(190, state({ mouse: true }), 30)).toEqual({ kind: 'ignore' });
  });
  it('reports vertical drags at most one screen per frame, even across touches', () => {
    const t = new TouchScroll();
    const mouse = state({ mouse: true, rows: 4 });
    t.start(100, 30);
    expect(t.move(137, mouse, 32)).toEqual({ kind: 'reports', count: 2, up: true });
    expect(t.move(250, mouse, 33)).toEqual({ kind: 'reports', count: 2, up: true });
    t.end();
    t.start(250, 30);
    expect(t.move(200, mouse, 30)).toEqual({ kind: 'ignore' });
    t.nextFrame();
    expect(t.move(182, mouse, 30)).toEqual({ kind: 'reports', count: 1, up: false });
  });
  it('ignores taps and mostly sideways drags with mouse tracking', () => {
    const t = new TouchScroll();
    const mouse = state({ mouse: true, altScreen: true });
    t.start(100, 20);
    expect(t.move(100, mouse, 20)).toEqual({ kind: 'ignore' });
    expect(t.move(125, mouse, 90)).toEqual({ kind: 'ignore' });
    expect(t.move(145, mouse, 91)).toEqual({ kind: 'ignore' });
  });
  it('discards movement when the program releases the mouse', () => {
    const t = new TouchScroll();
    const alt = state({ altScreen: true });
    t.start(100);
    expect(t.move(91, { ...alt, mouse: true })).toEqual({ kind: 'ignore' });
    expect(t.move(82, alt)).toEqual({ kind: 'ignore' });
    expect(t.move(73, alt)).toEqual({ kind: 'arrows', count: 1, up: false });
  });
  it('does nothing before a touch starts or after it ends', () => {
    const t = new TouchScroll();
    expect(t.move(100, state())).toEqual({ kind: 'ignore' });
    t.start(100); t.end();
    expect(t.move(0, state())).toEqual({ kind: 'ignore' });
  });
});
