import { hasHidden, visible } from './hidden';
import { inEmojiSequence } from '../terminal/clipboard';

/** Longer untrusted text shown as written (a task's detail, t-942): `\r\n` is one line break, and the joiner or variation selector of an
 *  emoji sequence stays (`inEmojiSequence`, as ADR-0150's offers keep them), so a family or a heart with its selector reads as one emoji.
 *  Everything else is as strict as [`visible`]: a lone joiner, a selector after a letter, a lone CR, every direction control, C0 and C1
 *  control and other hidden character still shows as its escape. A sequence is judged on the text as given, so anything between its
 *  parts breaks it. */
export function visibleText(raw: string): string {
  const text = raw.replace(/\r\n/g, '\n');
  if (!hasHidden(text)) return text;
  const cps = Array.from(text, (ch) => ch.codePointAt(0) ?? 0);
  let out = '';
  for (let i = 0; i < cps.length; i++) {
    const ch = String.fromCodePoint(cps[i] ?? 0);
    out += hasHidden(ch) && !inEmojiSequence(cps, i) ? visible(ch) : ch;
  }
  return out;
}
