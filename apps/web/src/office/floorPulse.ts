import type { FloorPaint } from './scenery';

export const FLOOR_PULSE_MS = 1200;

/** One timer for the visible floors that need attention. State and geometry changes register their own paint functions. */
export class FloorPulse {
  private floors = new Set<FloorPaint>();
  private timer?: ReturnType<typeof setInterval>;
  private enabled = false;
  private dimmed = false;

  constructor(private redraw: () => void) {}

  /** Register a needs-you floor and return its current shade for the caller's state repaint. */
  track(paint: FloorPaint, needsYou: boolean): boolean {
    if (needsYou) this.floors.add(paint);
    else this.floors.delete(paint);
    this.sync();
    return this.dimmed;
  }

  setEnabled(enabled: boolean) {
    if (this.enabled === enabled) return;
    this.enabled = enabled;
    const restore = !enabled && this.dimmed;
    this.sync();
    if (restore) this.paint();
  }

  clear() {
    this.floors.clear();
    this.sync();
  }

  private paint() {
    for (const repaint of this.floors) repaint('needs-you', this.dimmed);
    this.redraw();
  }

  private sync() {
    if (this.enabled && this.floors.size) {
      this.timer ??= setInterval(() => {
        this.dimmed = !this.dimmed;
        this.paint();
      }, FLOOR_PULSE_MS);
    } else {
      clearInterval(this.timer);
      this.timer = undefined;
      this.dimmed = false;
    }
  }
}
