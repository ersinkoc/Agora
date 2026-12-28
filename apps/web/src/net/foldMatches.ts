import { searchFold } from '../searchFold';

/** Where a match stands in the text as written: UTF-16 offsets, the end not included. */
export type Span = readonly [start: number, end: number];

const PLAIN = /^[\x00-\x7f]*$/; // eslint-disable-line no-control-regex -- each character folds to one

/** Where `term` is in `text`, as [`searchFold`] compares them (any case, with or without accents), in the text's own offsets: folding may
 *  change a text's length ("ﬁ" is two letters, an accent of its own none), so a match in the folded text is taken back character by
 *  character. A character the match only touches is in it whole, with the accents that follow it. Matches do not overlap; at most `max`. */
export function foldMatches(text: string, term: string, max = Infinity): Span[] {
  const wanted = searchFold(term.trim());
  if (!wanted) return [];
  const out: Span[] = [];
  let folded = searchFold(text);
  if (PLAIN.test(text)) {
    for (let at = folded.indexOf(wanted); at >= 0 && out.length < max; at = folded.indexOf(wanted, at + wanted.length)) out.push([at, at + wanted.length]);
    return out;
  }
  if (!folded.includes(wanted)) return [];
  // For each unit of the folded text, the character it came from; one more entry for the end.
  const from: number[] = [];
  const next: number[] = [];
  let joined = '';
  let at = 0;
  for (const ch of text) {
    const f = searchFold(ch);
    // An accent of its own folds to nothing: it belongs to the character before it.
    if (f === '' && next.length > 0) for (let i = next.length - 1, end = next[i] as number; i >= 0 && next[i] === end; i--) next[i] = at + ch.length;
    for (let i = 0; i < f.length; i++) { from.push(at); next.push(at + ch.length); }
    joined += f;
    at += ch.length;
  }
  // The whole text and its characters one by one fold alike, but for a letter whose small form depends on its place (the Greek sigma at
  // a word's end), which keeps the length. Should they ever differ in length, the one the offsets belong to is searched.
  if (folded.length !== joined.length) folded = joined;
  for (let i = folded.indexOf(wanted); i >= 0 && out.length < max; i = folded.indexOf(wanted, i + wanted.length)) out.push([from[i] as number, next[i + wanted.length - 1] as number]);
  return out;
}
