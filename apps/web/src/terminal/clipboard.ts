// OSC 52 lets a program put text on the user's clipboard. What a program prints is untrusted (it may be another agent's words or a file
// it was shown), and clipboard text ends up pasted into a shell: the window therefore never writes it by itself. It shows what the
// program offered and copies only when the user presses Copy (docs/security/threat-model.md T106). A request to READ the clipboard is
// never answered.

import { hasHidden } from '../net/hidden';

/** The largest offer: its text, decoded, in UTF-8 bytes (and so at most this many characters). #1263: a whole agent reply fits. */
export const MAX_OFFER = 256 * 1024;
/** At most one new offer per this many milliseconds; one that is still pending is never replaced. */
export const OFFER_GAP_MS = 2000;

// Control characters other than a line break and a tab, bidirectional controls and invisible format characters make an offer
// unshowable: it is dropped (they make a text read differently from what it does). A line break is shown, and the card says how many
// lines there are (a pasted line runs as a command in a shell); `\r\n` counts as one, and a lone `\r` (which would let a line hide the
// one before it in a terminal) is refused.
const UNSHOWABLE = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u;
const LINE_BREAKS_AND_TABS = /[\n\t]/g;

/** The text a `52;Pc;Pd` request offers, or `undefined` for a read request, anything malformed, an empty text or one too large. */
export function clipboardOffer(data: string): string | undefined {
  const semi = data.indexOf(';');
  if (semi < 0) return undefined;
  const payload = data.slice(semi + 1);
  if (payload === '?' || payload === '') return undefined;
  if (payload.length > Math.ceil(MAX_OFFER * 4 / 3) + 4 || !/^[A-Za-z0-9+/]*={0,2}$/.test(payload)) return undefined;
  try {
    const bin = atob(payload);
    if (bin.length > MAX_OFFER) return undefined;
    return showableText(new TextDecoder('utf-8', { fatal: true }).decode(Uint8Array.from(bin, (c) => c.charCodeAt(0))));
  } catch { return undefined; }
}

/** Text the window may offer for the clipboard, with `\r\n` made `\n`, or `undefined` when it is empty (or only line breaks and tabs)
 * or holds what an offer refuses (above). The OSC 52 offer and the agent's last reply (ADR-0150) both go through it. */
export function showableText(raw: string): string | undefined {
  const text = raw.replace(/\r\n/g, '\n');
  if (text.length === 0 || /^[\n\t]*$/.test(text)) return undefined;
  const rest = text.replace(LINE_BREAKS_AND_TABS, '');
  return !UNSHOWABLE.test(rest) && !hasHidden(rest) ? text : undefined;
}

/** How many lines an offer spans (a trailing line break ends the last line, it does not start another). */
export function offerLines(text: string): number {
  let n = 1;
  for (let i = 0; i < text.length - 1; i++) if (text.charCodeAt(i) === 10) n++;
  return n;
}

/** Lets an offer through only when none is pending and the last one was long enough ago. */
export class OfferGate {
  private last = Number.NEGATIVE_INFINITY;
  accept(now: number, pending: boolean): boolean {
    if (pending || now - this.last < OFFER_GAP_MS) return false;
    this.last = now;
    return true;
  }
}

// Text pasted into a terminal reaches a program as typed. With bracketed paste on, the program trusts the end marker `ESC [ 201 ~`, so
// pasted text that carries it (or any escape sequence) could end the paste early and have the rest run as typed commands. No escape
// and no other control character survives except tab and line breaks; C1 controls go too.
export function sanitizePaste(text: string): string {
  return text.replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/g, '');
}
