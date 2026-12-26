type Timers = Pick<Window, 'setTimeout' | 'clearTimeout' | 'requestAnimationFrame' | 'cancelAnimationFrame'> & Partial<Pick<Window, 'requestIdleCallback' | 'cancelIdleCallback'>>;

/** Runs `run` once the frame being drawn is on the screen and the browser is idle: two frames first (the first frame callback comes
 *  before the frame that draws the page, and an idle period can come before that frame is shown), then `requestIdleCallback` where
 *  there is one (WebKit has none: a short timer). Returns its cancel. */
export function afterPaint(run: () => void, w: Timers = window): () => void {
  let cancel = () => {};
  const idle = () => {
    if (w.requestIdleCallback && w.cancelIdleCallback) {
      const id = w.requestIdleCallback(run, { timeout: 2000 });
      cancel = () => w.cancelIdleCallback?.(id);
    } else {
      const id = w.setTimeout(run, 200);
      cancel = () => w.clearTimeout(id);
    }
  };
  const first = w.requestAnimationFrame(() => {
    const second = w.requestAnimationFrame(idle);
    cancel = () => w.cancelAnimationFrame(second);
  });
  cancel = () => w.cancelAnimationFrame(first);
  return () => cancel();
}
