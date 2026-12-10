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
// unshowable: it is dropped (they make a text read differently from what it does), except inside an emoji sequence (below). A line break is shown, and the card says how many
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
  if (!UNSHOWABLE.test(rest) && !hasHidden(rest)) return text;
  // Something hidden: each such character must belong to an emoji sequence (line breaks and tabs are ordinary characters here, so a
  // sequence never spans one).
  const cps = Array.from(text, (ch) => ch.codePointAt(0) ?? 0);
  for (let i = 0; i < cps.length; i++) {
    const c = cps[i] ?? 0;
    if (c === 10 || c === 9) continue;
    const ch = String.fromCodePoint(c);
    if ((UNSHOWABLE.test(ch) || hasHidden(ch)) && !inEmojiSequence(cps, i)) return undefined;
  }
  return text;
}

/** ADR-0150 with T106: the emoji code points (Extended_Pictographic, Unicode 17.0) a variation selector may follow and a joiner may join;
 * the one list in crates/agora-core/src/pictographic.txt, which the TUI uses too. */
export const PICTOGRAPHIC_RANGES: readonly (readonly [number, number])[] = [
  [0x00a9, 0x00a9], [0x00ae, 0x00ae], [0x203c, 0x203c], [0x2049, 0x2049], [0x2122, 0x2122], [0x2139, 0x2139],
  [0x2194, 0x2199], [0x21a9, 0x21aa], [0x231a, 0x231b], [0x2328, 0x2328], [0x23cf, 0x23cf], [0x23e9, 0x23f3],
  [0x23f8, 0x23fa], [0x24c2, 0x24c2], [0x25aa, 0x25ab], [0x25b6, 0x25b6], [0x25c0, 0x25c0], [0x25fb, 0x25fe],
  [0x2600, 0x2604], [0x260e, 0x260e], [0x2611, 0x2611], [0x2614, 0x2615], [0x2618, 0x2618], [0x261d, 0x261d],
  [0x2620, 0x2620], [0x2622, 0x2623], [0x2626, 0x2626], [0x262a, 0x262a], [0x262e, 0x262f], [0x2638, 0x263a],
  [0x2640, 0x2640], [0x2642, 0x2642], [0x2648, 0x2653], [0x265f, 0x2660], [0x2663, 0x2663], [0x2665, 0x2666],
  [0x2668, 0x2668], [0x267b, 0x267b], [0x267e, 0x267f], [0x2692, 0x2697], [0x2699, 0x2699], [0x269b, 0x269c],
  [0x26a0, 0x26a1], [0x26a7, 0x26a7], [0x26aa, 0x26ab], [0x26b0, 0x26b1], [0x26bd, 0x26be], [0x26c4, 0x26c5],
  [0x26c8, 0x26c8], [0x26ce, 0x26cf], [0x26d1, 0x26d1], [0x26d3, 0x26d4], [0x26e9, 0x26ea], [0x26f0, 0x26f5],
  [0x26f7, 0x26fa], [0x26fd, 0x26fd], [0x2702, 0x2702], [0x2705, 0x2705], [0x2708, 0x270d], [0x270f, 0x270f],
  [0x2712, 0x2712], [0x2714, 0x2714], [0x2716, 0x2716], [0x271d, 0x271d], [0x2721, 0x2721], [0x2728, 0x2728],
  [0x2733, 0x2734], [0x2744, 0x2744], [0x2747, 0x2747], [0x274c, 0x274c], [0x274e, 0x274e], [0x2753, 0x2755],
  [0x2757, 0x2757], [0x2763, 0x2764], [0x2795, 0x2797], [0x27a1, 0x27a1], [0x27b0, 0x27b0], [0x27bf, 0x27bf],
  [0x2934, 0x2935], [0x2b05, 0x2b07], [0x2b1b, 0x2b1c], [0x2b50, 0x2b50], [0x2b55, 0x2b55], [0x3030, 0x3030],
  [0x303d, 0x303d], [0x3297, 0x3297], [0x3299, 0x3299], [0x1f004, 0x1f004], [0x1f02c, 0x1f02f], [0x1f094, 0x1f09f],
  [0x1f0af, 0x1f0b0], [0x1f0c0, 0x1f0c0], [0x1f0cf, 0x1f0d0], [0x1f0f6, 0x1f0ff], [0x1f170, 0x1f171], [0x1f17e, 0x1f17f],
  [0x1f18e, 0x1f18e], [0x1f191, 0x1f19a], [0x1f1ae, 0x1f1e5], [0x1f201, 0x1f20f], [0x1f21a, 0x1f21a], [0x1f22f, 0x1f22f],
  [0x1f232, 0x1f23a], [0x1f23c, 0x1f23f], [0x1f249, 0x1f25f], [0x1f266, 0x1f321], [0x1f324, 0x1f393], [0x1f396, 0x1f397],
  [0x1f399, 0x1f39b], [0x1f39e, 0x1f3f0], [0x1f3f3, 0x1f3f5], [0x1f3f7, 0x1f3fa], [0x1f400, 0x1f4fd], [0x1f4ff, 0x1f53d],
  [0x1f549, 0x1f54e], [0x1f550, 0x1f567], [0x1f56f, 0x1f570], [0x1f573, 0x1f57a], [0x1f587, 0x1f587], [0x1f58a, 0x1f58d],
  [0x1f590, 0x1f590], [0x1f595, 0x1f596], [0x1f5a4, 0x1f5a5], [0x1f5a8, 0x1f5a8], [0x1f5b1, 0x1f5b2], [0x1f5bc, 0x1f5bc],
  [0x1f5c2, 0x1f5c4], [0x1f5d1, 0x1f5d3], [0x1f5dc, 0x1f5de], [0x1f5e1, 0x1f5e1], [0x1f5e3, 0x1f5e3], [0x1f5e8, 0x1f5e8],
  [0x1f5ef, 0x1f5ef], [0x1f5f3, 0x1f5f3], [0x1f5fa, 0x1f64f], [0x1f680, 0x1f6c5], [0x1f6cb, 0x1f6d2], [0x1f6d5, 0x1f6e5],
  [0x1f6e9, 0x1f6e9], [0x1f6eb, 0x1f6f0], [0x1f6f3, 0x1f6ff], [0x1f7da, 0x1f7ff], [0x1f80c, 0x1f80f], [0x1f848, 0x1f84f],
  [0x1f85a, 0x1f85f], [0x1f888, 0x1f88f], [0x1f8ae, 0x1f8af], [0x1f8bc, 0x1f8bf], [0x1f8c2, 0x1f8cf], [0x1f8d9, 0x1f8ff],
  [0x1f90c, 0x1f93a], [0x1f93c, 0x1f945], [0x1f947, 0x1f9ff], [0x1fa58, 0x1fa5f], [0x1fa6e, 0x1faff], [0x1fc00, 0x1fffd],
];

export function isPictographic(cp: number): boolean {
  let lo = 0;
  let hi = PICTOGRAPHIC_RANGES.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    const [a, b] = PICTOGRAPHIC_RANGES[mid] ?? [0, -1];
    if (cp < a) hi = mid - 1; else if (cp > b) lo = mid + 1; else return true;
  }
  return false;
}

/** Whether the hidden code point at `i` belongs to an emoji sequence (as `agora_core::text::in_emoji_sequence`): a variation selector
 * (U+FE0E, U+FE0F) right after an emoji, or U+FE0F in a keycap (`[0-9#*]`, U+FE0F, U+20E3); a zero width joiner between two emoji, the
 * first maybe with its skin tone (U+1F3FB–1F3FF) or its U+FE0F. Any other hidden character, and these anywhere else, is not. */
export function inEmojiSequence(cps: readonly number[], i: number): boolean {
  const c = cps[i];
  const prev = i > 0 ? cps[i - 1] : undefined;
  const next = cps[i + 1];
  const emoji = (x: number | undefined) => x !== undefined && isPictographic(x);
  if (c === 0xfe0e) return emoji(prev);
  if (c === 0xfe0f) {
    const keycapBase = prev !== undefined && ((prev >= 0x30 && prev <= 0x39) || prev === 0x23 || prev === 0x2a);
    return emoji(prev) || (keycapBase && next === 0x20e3);
  }
  if (c === 0x200d) {
    const skin = prev !== undefined && prev >= 0x1f3fb && prev <= 0x1f3ff && i > 1 && emoji(cps[i - 2]);
    const selected = prev === 0xfe0f && i > 1 && emoji(cps[i - 2]);
    return emoji(next) && (emoji(prev) || skin || selected);
  }
  return false;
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
