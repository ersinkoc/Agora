// t-3728 (ADR-0041 Amendment B, C): keys typed into a terminal whose machine wants the owner's OK first are held, in the order they
// were typed, and typed once the OK is given; nothing typed is lost. A key the machine refused for want of a grant starts the hold, a
// key typed while it holds waits beside it, and the refusals of keys already on their way join it in the order those keys were sent.
// Allow sends them all, in order, before any new key; Not now drops them. A key sent again after Allow and refused again is not held
// again, so an answer that did not cover it never asks in a loop.
//
// What is held is always the start of what was typed, never a part with a hole: once a key does not fit ([`MAX_HELD_BYTES`]), nothing
// typed from it on is kept, so Allow never types a command whose middle was dropped.
//
// A key sent before Allow and refused after it is sent again, so a key typed after Allow could overtake it. Allow does not trust that
// the refusals of keys sent before it have all arrived (answers can come back in another order than the keys were sent): while any of
// those keys is unanswered, what Allow releases and what is typed after it waits; then it all goes at once, in the order typed.

/** Most bytes held: a paste larger than this while the question shows is cut, and `cut` says so. */
export const MAX_HELD_BYTES = 64 * 1024;

export interface TypingState {
  /** The machine refused a key for want of the owner's OK, and keys wait. */
  holding: boolean;
  /** Keys (inputs) waiting, as typed: a paste is one. */
  held: number;
  /** More was typed than is held ([`MAX_HELD_BYTES`]): everything from the key that did not fit on is dropped. */
  cut: boolean;
  /** The OK is being given: Not now and Esc wait for its outcome. */
  answering: boolean;
}

/** `send` types `bytes` into the terminal and calls `answered` once the machine answers: `refused` when it was for want of a grant. */
export type SendTyped = (bytes: Uint8Array, answered: (refused: boolean) => void) => void;

export class TypingHold {
  private seq = 0;
  /** Keys sent up to this number are answered by the owner: refusals that arrive for them later are not a new question. */
  private settled = 0;
  /** How `settled` was reached: their refusals are sent again after Allow, dropped after Not now. */
  private settledBy: 'allow' | 'drop' = 'drop';
  /** Keys sent and not yet answered by the machine. */
  private readonly inflight = new Set<number>();
  private items: { seq: number; bytes: Uint8Array }[] = [];
  private bytes = 0;
  private holding = false;
  /** Allow was given, and keys sent before it are still unanswered: everything waits for them (see the file comment). */
  private draining = false;
  /** The first key that did not fit: it and every later key of this question are dropped. */
  private cutAt: number | undefined;
  /** The same for keys typed after Allow while it drains. */
  private afterCutAt: number | undefined;
  private answering = false;
  private snapshot: TypingState = { holding: false, held: 0, cut: false, answering: false };
  private readonly listeners = new Set<() => void>();

  constructor(private readonly send: SendTyped) {}

  /** The person typed `bytes`. */
  type(bytes: Uint8Array): void {
    const seq = ++this.seq;
    if (this.holding || this.draining) { this.keep(seq, bytes); this.changed(); return; }
    this.sendTracked(seq, bytes);
  }

  private sendTracked(seq: number, bytes: Uint8Array): void {
    this.inflight.add(seq);
    this.send(bytes, (refused) => this.answered(seq, bytes, refused));
  }

  private answered(seq: number, bytes: Uint8Array, refused: boolean): void {
    this.inflight.delete(seq);
    if (seq <= this.settled) {
      // Sent before the owner's answer and refused after it: after Allow it goes with the rest, in its place (once: a second refusal
      // is the answer's); after Not now it is dropped with the rest.
      if (refused && this.settledBy === 'allow' && this.draining) this.keep(seq, bytes);
      this.flushIfAnswered();
      return;
    }
    if (!refused) return;
    this.holding = true;
    this.keep(seq, bytes);
    this.changed();
  }

  private keep(seq: number, bytes: Uint8Array): void {
    // Keys typed after Allow while it drains belong to no question: the cut of the one answered does not reach them, but they have a
    // cap and a cut of their own (an answer that never comes on a link that stays open must not let them grow without end).
    const asked = !this.draining || seq <= this.settled;
    const cutAt = asked ? this.cutAt : this.afterCutAt;
    if (cutAt !== undefined && seq >= cutAt) return;
    this.bytes += bytes.length;
    // In the order typed: a refusal of a key sent earlier can arrive after a key typed since.
    let i = this.items.length;
    while (i > 0 && (this.items[i - 1]?.seq ?? 0) > seq) i--;
    this.items.splice(i, 0, { seq, bytes });
    if (this.bytes <= MAX_HELD_BYTES) return;

    // Find the first item that does not fit in typing order. A later paste can make an earlier refusal appear to overflow.
    let keptBytes = 0;
    for (const [index, item] of this.items.entries()) {
      if (keptBytes + item.bytes.length > MAX_HELD_BYTES) {
        // Everything from here on is dropped: each group's cut moves to its own first dropped key, so a
        // pre-Allow cut cannot hide that a post-Allow key was also dropped and let a later one through.
        for (const dropped of this.items.slice(index)) {
          if (this.draining && dropped.seq > this.settled) {
            this.afterCutAt = Math.min(this.afterCutAt ?? dropped.seq, dropped.seq);
          } else {
            this.cutAt = Math.min(this.cutAt ?? dropped.seq, dropped.seq);
          }
        }
        this.items.length = index;
        this.bytes = keptBytes;
        break;
      }
      keptBytes += item.bytes.length;
    }
  }

  /** The OK is being signed and sent: Not now waits for it. */
  answer(on: boolean): void {
    this.answering = on;
    this.changed();
  }

  /** The OK was given: every held key is typed, in order, before any new one. */
  release(): void {
    this.settled = this.seq;
    this.settledBy = 'allow';
    this.holding = false;
    this.answering = false;
    this.draining = true;
    this.flushIfAnswered();
    this.changed();
  }

  /** Try again without a new OK (it may have been given from another device): the held keys are sent, in order, and a refusal holds
   *  them again. */
  retry(): void {
    if (!this.holding || this.answering) return;
    const items = this.items;
    this.items = [];
    this.bytes = 0;
    this.cutAt = undefined;
    this.holding = false;
    for (const it of items) this.sendTracked(it.seq, it.bytes);
    this.changed();
  }

  private flushIfAnswered(): void {
    if (!this.draining) return;
    for (const s of this.inflight) if (s <= this.settled) return;
    // All at once, in order: the machine writes a terminal's keys in the order they come (one worker for a terminal's input), even
    // when its answers come back in another order (an end-to-end run saw them answered a, c, b and read as abc).
    const items = this.items;
    this.draining = false;
    this.items = [];
    this.bytes = 0;
    this.cutAt = undefined;
    this.afterCutAt = undefined;
    // A refusal here is not held again: a released key was covered by the answer just given, and a key typed while Allow waited was
    // typed under it too; one the grant somehow did not cover asks at the next key.
    for (const it of items) this.send(it.bytes, () => {});
    this.changed();
  }

  /** Not now: the held keys are dropped. The next key typed asks again. Not while the OK is being given. */
  drop(): void {
    if (this.answering) return;
    this.items = [];
    this.bytes = 0;
    this.cutAt = undefined;
    this.afterCutAt = undefined;
    this.holding = false;
    this.draining = false;
    this.settled = this.seq;
    this.settledBy = 'drop';
    this.changed();
  }

  state(): TypingState { return this.snapshot; }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  }

  private changed(): void {
    const s = this.snapshot;
    const held = this.holding ? this.items.length : 0;
    const cut = this.holding && this.cutAt !== undefined;
    if (s.holding === this.holding && s.held === held && s.cut === cut && s.answering === this.answering) return;
    this.snapshot = { holding: this.holding, held, cut, answering: this.answering };
    for (const l of [...this.listeners]) l();
  }
}
