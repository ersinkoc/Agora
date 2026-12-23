import { type TerminalEvent } from './frames';
import type { GrantAsk } from '../net/grant';
import type { TypingState } from './typingHold';
import type { TypingLostState } from './typingWatch';

/** t-3728: the keys a machine refused for want of the owner's OK, held until they answer (typingHold.ts). `ask` is the OK to sign
 *  for typing into this terminal's agent on `node`. */
export interface TypingGate {
  node: string;
  ask: GrantAsk;
  state(): TypingState;
  subscribe(listener: () => void): () => void;
  /** The OK was given: the held keys are typed, in order. */
  release(): void;
  /** Not now: the held keys are dropped (not while the OK is being given). */
  drop(): void;
  /** The OK is being signed and sent (`true`), or that failed (`false`). */
  answer(on: boolean): void;
  /** Send the held keys again without a new OK (it may have come from another device); still refused, they are held again. */
  retry(): void;
}

/** F518222: what the person typed that ended without the machine's answer (typingWatch.ts). */
export interface TypingLostGate {
  state(): TypingLostState;
  subscribe(listener: () => void): () => void;
  /** The person closed the line. */
  dismiss(): void;
}

// Where a terminal's bytes come from. The hub connection implements this; until it exists the demo source stands in.
export interface TerminalSession {
  /** `automatic`: the terminal's own reply to the program (focus, cursor position, device attributes), not the person typing: it
   *  never raises the typing grant question (replies.ts). */
  sendInput(bytes: Uint8Array, opts?: { automatic?: boolean }): void;
  /** A shared clipboard paste is attempted once and never joins the typing approval queue. */
  pasteShared?(bytes: Uint8Array): Promise<boolean>;
  resize(cols: number, rows: number): void;
  close(): void;
  /** ADR-0100 Amendment B: what the last history replay gave back (its lines, and whether it reached the node's caps), once one came
   *  with a screen; undefined when the last screen came without history. The window reads it to tell a complete rebuild from a cut one. */
  historyGiven?(): { lines: number; capped: boolean } | undefined;
  /** Present when the machine may ask for the owner's OK before it takes typing (the hub's sessions). */
  typing?: TypingGate;
  /** Present when what is typed can be lost on its way (the hub's sessions). */
  lost?: TypingLostGate;
}

// `historyLines`: how many lines of history the window wants before the first screen (ADR-0100 decision 2), its own history
// setting; the node sends at most what it keeps. The window that asks has no history of its own yet (a first open, a reload, a
// remount). A source asks for it only until that window has a screen: after a reconnect or falling behind it asks for none, because
// the window keeps its own (often longer) history and a replay would repeat it.
export interface ConnectOptions {
  historyLines?: number;
  /** t-13780: the machine refused the terminal, with its code. The source asks again a little later all the same (a restart brings an
   *  agent's terminal back), until the session is closed. */
  onRefused?(code: string): void;
}

export interface TerminalSource {
  connect(onEvent: (e: TerminalEvent) => void, options?: ConnectOptions): TerminalSession;
}

// A local stand-in: paints a prompt and echoes what is typed, so the Focus view is usable without a node.
export function demoSource(banner: string): TerminalSource {
  return {
    connect(onEvent) {
      const enc = new TextEncoder();
      const dec = new TextDecoder();
      onEvent({ type: 'snapshot', bytes: enc.encode(`${banner.replace(/\n/g, '\r\n')}\r\n$ `) });
      return {
        sendInput(bytes) {
          const text = dec.decode(bytes);
          const out = text.replace(/\r/g, '\r\n$ ').replace(/\x7f/g, '\b \b');
          onEvent({ type: 'data', bytes: enc.encode(out) });
        },
        // No node: the terminal takes the size that fits, as a node with this one window would give it.
        resize(cols, rows) { onEvent({ type: 'resize', cols, rows }); },
        close() {},
      };
    },
  };
}
