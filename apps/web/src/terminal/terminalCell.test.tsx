// @vitest-environment jsdom
// A fixed-size pane, with the real renderer and sizing controller. Only xterm draws a pretend cell.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { TerminalView } from './TerminalView';
import { DEFAULT_PREFS, setTerminalPrefs } from './prefs';

const cell = vi.hoisted(() => ({ cols: 46, lose: () => {}, measure: vi.fn() }));
vi.mock('./fit', () => ({ fitOf: () => { cell.measure(); return { cols: cell.cols, rows: 24 }; } }));
vi.mock('@xterm/addon-webgl', () => ({ WebglAddon: class {
  onContextLoss(fn: () => void) { cell.lose = fn; }
  dispose() { cell.cols = 44; }
} }));
vi.mock('@xterm/xterm', () => ({ Terminal: class {
  element?: HTMLElement;
  options = {};
  unicode = {};
  buffer = { normal: { length: 0 }, active: { baseY: 0, viewportY: 0 } };
  parser = { registerOscHandler() {}, registerCsiHandler() {}, registerEscHandler() {} };
  open(el: HTMLElement) {
    this.element = el;
    const canvas = document.createElement('canvas');
    canvas.width = 352;
    canvas.getBoundingClientRect = () => new DOMRect(0, 0, 352, 240);
    const screen = document.createElement('div');
    screen.className = 'xterm-screen';
    screen.append(canvas);
    el.append(screen);
  }
  loadAddon() {} attachCustomKeyEventHandler() {} onScroll() {} onSelectionChange() {}
  onResize() {} onWriteParsed() {} onBell() {} onData() {} onBinary() {} dispose() {} focus() {}
} }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root;
const queries = new Set<EventTarget>();
const resize = vi.fn();
beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal('devicePixelRatio', 2);
  vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
  vi.stubGlobal('matchMedia', (media: string) => {
    const query = Object.assign(new EventTarget(), { media, matches: false });
    if (media.includes('resolution')) queries.add(query);
    return query;
  });
  cell.cols = 46;
  cell.measure.mockClear();
  resize.mockClear();
  setTerminalPrefs({ gpu: true });
  root = createRoot(document.createElement('div'));
  act(() => root.render(<TerminalView label="Terminal" source={{ connect: () => ({ resize, close() {}, sendInput() {} }) }} />));
  expect(resize.mock.calls).toEqual([[46, 24]]);
});
afterEach(() => {
  act(() => root.unmount());
  setTerminalPrefs(DEFAULT_PREFS);
  queries.clear();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('fits the wider page cell on the frame after the GPU check gives up the canvas', () => {
  act(() => vi.advanceTimersByTime(250));
  expect(cell.cols).toBe(44);
  expect(cell.measure).toHaveBeenCalledTimes(1);
  act(() => vi.advanceTimersByTime(20));
  expect(resize.mock.calls).toEqual([[46, 24], [44, 24]]);
});

it('measures once after context loss and successive screen scale changes, and cancels on unmount', () => {
  const scale = (dpr: number) => {
    vi.stubGlobal('devicePixelRatio', dpr);
    [...queries.values()].at(-1)?.dispatchEvent(new Event('change'));
  };
  act(() => { cell.lose(); scale(1.5); scale(1); });
  expect(cell.measure).toHaveBeenCalledTimes(1);
  act(() => vi.advanceTimersByTime(20));
  expect(cell.measure).toHaveBeenCalledTimes(2);
  expect(resize).toHaveBeenLastCalledWith(44, 24);
  act(() => { cell.cols = 45; scale(2); vi.advanceTimersByTime(20); });
  expect(resize).toHaveBeenLastCalledWith(45, 24);
  act(() => { scale(1); root.render(null); });
  act(() => { scale(2); vi.advanceTimersByTime(300); });
  expect(cell.measure).toHaveBeenCalledTimes(3);
});

it('refits on context loss alone without waiting for the delayed GPU check', () => {
  act(() => { cell.lose(); vi.advanceTimersByTime(300); });
  expect(cell.measure).toHaveBeenCalledTimes(2);
  expect(resize.mock.calls).toEqual([[46, 24], [44, 24]]);
});

it('ignores window resizes at the same scale and handles a new scale even without a media event', () => {
  const size = () => window.dispatchEvent(new Event('resize'));
  act(() => { size(); vi.advanceTimersByTime(20); });
  expect(cell.measure).toHaveBeenCalledTimes(1);
  act(() => { vi.stubGlobal('devicePixelRatio', 1); size(); size(); vi.advanceTimersByTime(20); });
  expect(cell.measure).toHaveBeenCalledTimes(2);
  expect(resize).toHaveBeenCalledTimes(1);
});
