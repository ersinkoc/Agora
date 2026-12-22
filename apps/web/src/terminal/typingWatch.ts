// F518222: what the person typed and nobody can vouch for. Every key the window sends to a machine is answered; one that ends without
// the machine's answer (the window's own link ended, the machine was away, or no answer came in time) may or may not have been typed.
// It is never sent again (a late Enter can do harm): the terminal says so (TypingLost.tsx), and the person looks at the screen.
//
// A refusal is an answer, with its own way of being told. The terminal's own replies and the pointer's reports are not tracked. Nothing
// typed is kept here, only that something was: it may be a password.

/** `away`: there is no link, so what is typed is not sent. `maybe`: there is one, and something typed before may not have arrived. */
export type TypingLostState = 'none' | 'away' | 'maybe';

/** Least time "may not have arrived" stays once it shows: a person typing on through a short cut would otherwise never see it, as the
 *  next key's answer takes it away. */
export const LOST_SHOWN_MS = 6000;

export class TypingLostWatch {
  private seq = 0;
  /** Something typed ended without an answer, and the person has not been told for long enough. */
  private lost = false;
  /** The last key sent when the latest loss was seen: only the answer to a later one says that typing works again. */
  private lostAt = 0;
  private worksAgain = false;
  private shownAt = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private snapshot: TypingLostState = 'none';
  private readonly listeners = new Set<() => void>();

  constructor(private up: boolean) {}

  /** A key of the person's goes out (or cannot): returns what `answered` and `unanswered` are told. */
  sent(): number { return ++this.seq; }

  /** The machine took it. */
  answered(seq: number): void {
    if (!this.lost || !this.up || this.worksAgain || seq <= this.lostAt) return;
    this.worksAgain = true;
    const left = this.shownAt + LOST_SHOWN_MS - performance.now(); // monotonic: a clock set back must not keep it
    if (left <= 0) this.dismiss();
    else this.timer = setTimeout(() => this.dismiss(), left);
  }

  /** It ended without an answer, or was never sent. */
  unanswered(): void {
    this.lost = true;
    this.lostAt = this.seq;
    this.startShowing();
  }

  /** The window's own link came up or went. */
  link(up: boolean): void {
    if (up === this.up) return;
    this.up = up;
    if (this.lost) this.startShowing();
  }

  /** The person closed the line, or typing works again. */
  dismiss(): void {
    this.stopTimer();
    this.lost = false;
    this.changed();
  }

  /** The terminal went away. */
  close(): void {
    this.stopTimer();
    this.listeners.clear();
  }

  state(): TypingLostState { return this.snapshot; }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  }

  private startShowing(): void {
    this.stopTimer();
    this.shownAt = performance.now();
    this.changed();
  }

  private stopTimer(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.worksAgain = false;
  }

  private changed(): void {
    const s: TypingLostState = !this.lost ? 'none' : this.up ? 'maybe' : 'away';
    if (s === this.snapshot) return;
    this.snapshot = s;
    for (const l of [...this.listeners]) l();
  }
}

// The pointer's reports, as xterm.js writes them: SGR (`CSI < … M|m`), urxvt (`CSI … M`) and the oldest form (`CSI M` and three bytes).
const MOUSE = /^\x1b\[(?:<\d+;\d+;\d+[Mm]|\d+;\d+;\d+M|M[\s\S]{3})$/;

/** Whether `bytes` is a report of the pointer, not a key or a paste. */
export function isMouseReport(bytes: Uint8Array): boolean {
  return bytes.length <= 40 && bytes[0] === 0x1b && MOUSE.test(String.fromCharCode(...bytes));
}

/** The error codes that say nothing about whether the machine typed it. Any other error is an answer. */
export function nobodyKnows(code: string | undefined): boolean {
  return code === 'node.offline' || code === 'node.timeout';
}
