// How many columns and rows fit a terminal's box (t-17793).
//
// xterm's own fit addon divides by `css.cell`, which its page renderer rounds: the whole canvas to a full pixel, shared out over the
// columns the terminal has now. So the same box gave 44 columns to a terminal of 80 and 45 to one of 44, and an agent whose pane was
// resized and put back was told a size it had not had. The device's cell is not rounded over the columns; it gives one answer for a box.
interface Cell { width: number; height: number }
interface Dimensions { css?: { cell?: Cell }; device?: { cell?: Cell } }
interface Loose { _core?: { _renderService?: { dimensions?: Dimensions } } }

/** xterm's place for its scroll bar (`DEFAULT_SCROLL_BAR_WIDTH`), kept free beside the text whenever the terminal scrolls back. */
const SCROLL_BAR_PX = 14;

/** The cell in CSS pixels, before xterm rounds the canvas (by half a pixel at most over all `cols` or `rows`). The rounded one when they
 *  are further apart than that (xterm does not know a change of the screen's scale yet) or when there is no other. Undefined: not drawn. */
export function cellOf(d: Dimensions | undefined, dpr: number, cols: number, rows: number): Cell | undefined {
  const css = d?.css?.cell, device = d?.device?.cell;
  if (!css || !(css.width > 0) || !(css.height > 0)) return undefined;
  const one = (rounded: number, exact: number, n: number) => (exact > 0 && Math.abs(exact - rounded) * n < 0.51 ? exact : rounded);
  return device ? { width: one(css.width, device.width / dpr, cols), height: one(css.height, device.height / dpr, rows) } : css;
}

export function fitOf(term: { element: HTMLElement | undefined; cols: number; rows: number; options: { scrollback?: number } }): { cols: number; rows: number } | undefined {
  const el = term.element, box = el?.parentElement, view = el?.ownerDocument.defaultView;
  const cell = cellOf((term as Loose)._core?._renderService?.dimensions, view?.devicePixelRatio || 1, term.cols, term.rows);
  if (!el || !box || !view || !cell) return undefined;
  const outer = view.getComputedStyle(box), own = view.getComputedStyle(el);
  // Rounded down once, at the end: a padding can be half a pixel (7.5 px at the smaller text size).
  const width = Math.floor(parseFloat(outer.width) - parseFloat(own.paddingLeft) - parseFloat(own.paddingRight) - (term.options.scrollback === 0 ? 0 : SCROLL_BAR_PX));
  const height = Math.floor(parseFloat(outer.height) - parseFloat(own.paddingTop) - parseFloat(own.paddingBottom));
  const cols = Math.max(2, Math.floor(width / cell.width)), rows = Math.max(1, Math.floor(height / cell.height));
  return Number.isFinite(cols) && Number.isFinite(rows) ? { cols, rows } : undefined;
}
