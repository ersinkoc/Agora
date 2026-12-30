// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { cellOf, fitOf } from './fit';

/** A terminal of `cols` columns as xterm's page renderer measures it (DomRenderer.ts, `_updateDimensions`): the canvas is rounded. */
function terminal(cols: number, char: number, box: { width: string; height: string }, rows = 24, dpr = 1, scrollback = 1000, padding = '8px') {
  const cell = { width: char * dpr, height: 15 };
  const css = { cell: { width: Math.round((cell.width * cols) / dpr) / cols, height: Math.round((cell.height * rows) / dpr) / rows } };
  const host = document.createElement('div'), element = document.createElement('div');
  Object.assign(host.style, box);
  element.style.padding = padding;
  host.append(element);
  document.body.append(host);
  return { element, cols, rows, options: { scrollback }, _core: { _renderService: { dimensions: { css, device: { cell } } } } };
}

describe('how many columns fit a box (t-17793)', () => {
  it('is one answer for a box, whatever columns the terminal has now', () => {
    // Measured in Chromium (13 px, a phone of 390 px) and WebKit; the last three widths are ones where the rounded cell gave two answers.
    for (const char of [7.82666015625, 8.0361328125]) for (const width of [382, 343, 390, 247, 464]) {
      const right = Math.floor((width - 30) / char);
      for (const cols of [2, 20, 43, 44, 45, 80, 200]) expect(fitOf(terminal(cols, char, { width: `${width}px`, height: '691px' }))?.cols, `${char} ${width} ${cols}`).toBe(right);
    }
    expect(fitOf(terminal(80, 7.82666015625, { width: '382px', height: '691px' }))).toEqual({ cols: 44, rows: 45 });
  });

  it('is one answer for the rows too, on a screen whose scale is no whole number', () => {
    const scale = window.devicePixelRatio;
    Object.defineProperty(window, 'devicePixelRatio', { configurable: true, value: 1.1 });
    try {
      const right = Math.floor(560 / (15 / 1.1));
      const rows = [1, 7, 24, 40, 41, 60].map((r) => fitOf(terminal(80, 7.8, { width: '800px', height: '576px' }, r, 1.1))?.rows);
      expect(rows).toEqual(rows.map(() => right));
    } finally { Object.defineProperty(window, 'devicePixelRatio', { configurable: true, value: scale }); }
  });

  it('keeps no place for a scroll bar without scrollback, and at least two columns and a row', () => {
    expect(fitOf(terminal(80, 8, { width: '336px', height: '100px' }, 24, 1, 0))?.cols).toBe(40);
    expect(fitOf(terminal(80, 8, { width: '336px', height: '100px' }))?.cols).toBe(38);
    expect(fitOf(terminal(80, 8, { width: '10px', height: '10px' }))).toEqual({ cols: 2, rows: 1 });
  });

  it('cannot say while the terminal is not drawn', () => {
    expect(fitOf({ element: undefined, cols: 80, rows: 24, options: {} })).toBeUndefined();
    for (const none of [0, NaN]) {
      const t = terminal(80, 8, { width: '336px', height: '100px' });
      t._core._renderService.dimensions.css.cell.width = none;
      expect(fitOf(t)).toBeUndefined();
    }
    expect(fitOf(terminal(80, 8, { width: 'auto', height: 'auto' }))).toBeUndefined();
  });

  it('counts a padding of half a pixel on both sides, and never gives a column that does not fit', () => {
    // 349 px less 2 x 7.5 and the scroll bar is 320, one pixel short of 41 columns.
    expect(fitOf(terminal(80, 7.82666015625, { width: '349px', height: '600px' }, 24, 1, 1000, '7.5px'))?.cols).toBe(40);
    // 15 px a row: 600 less 2 x 7.5 is 39 rows to the pixel, and 599 is not.
    expect(fitOf(terminal(80, 8, { width: '349px', height: '600px' }, 24, 1, 1000, '7.5px'))?.rows).toBe(39);
    expect(fitOf(terminal(80, 8, { width: '349px', height: '599.9px' }, 24, 1, 1000, '7.5px'))?.rows).toBe(38);
  });

  it('takes the rounded cell where xterm names no other, and says nothing rather than fail where it names none', () => {
    const css = { cell: { width: 8, height: 15 } };
    expect(cellOf({ css }, 1, 80, 24)).toEqual(css.cell);
    expect(cellOf({ css, device: {} }, 1, 80, 24)).toEqual(css.cell);
    for (const bad of [0, NaN]) expect(cellOf({ css, device: { cell: { width: bad, height: bad } } }, 1, 80, 24)).toEqual(css.cell);
    for (const d of [undefined, {}, { css: {} }, { device: css }]) expect(cellOf(d, 1, 80, 24)).toBeUndefined();
    const t = terminal(80, 8, { width: '336px', height: '100px' });
    expect(fitOf({ element: t.element, cols: 80, rows: 24, options: {} })).toBeUndefined();
  });

  it('keeps to the rounded cell while xterm does not know a new screen scale yet', () => {
    const d = { css: { cell: { width: 8.05, height: 15 } }, device: { cell: { width: 8.04, height: 15 } } };
    expect(cellOf(d, 1, 50, 24)?.width).toBe(8.04);
    expect(cellOf(d, 2, 50, 24)?.width).toBe(8.05);
  });
});
