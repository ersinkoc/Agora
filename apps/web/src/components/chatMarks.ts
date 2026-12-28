import { foldMatches } from '../net/foldMatches';

// t-16198: the marks of a search in a conversation, laid over the text by the browser (the CSS Custom Highlight API). The page's elements
// are never changed for them, so a formatted answer stays as it is drawn and the log is not drawn again. A browser without them marks
// nothing here (`marksSupported`); the place then frames the entry.

const ALL = 'chat-find';
const NOW = 'chat-find-now';
type Registry = Map<string, Set<AbstractRange> & { priority?: number }>;
const registry = (): Registry | undefined => (globalThis as { CSS?: { highlights?: Registry } }).CSS?.highlights;
export const marksSupported = (): boolean => registry() !== undefined && typeof Highlight === 'function';

// Text that is not the conversation's own: a button, words only a screen reader is told, an entry's foot with its time.
const SKIP = 'button, .sr-only, [aria-hidden="true"], [data-user-foot], [data-reply-foot], svg';
// A match never runs from one of these into the next: a list item, a table's cell, a paragraph.
const BLOCK = 'p, li, td, th, pre, h1, h2, h3, h4, h5, h6, blockquote, div, section, summary, details, ul, ol, table';

/** Where `term` stands in the text drawn in `root`, in reading order, also where a match runs over a change of style ("**bas**ket"). */
export function markRanges(root: Element, term: string, max = 500): Range[] {
  const nodes: { node: Text; at: number }[] = [];
  let text = '';
  let block: Element | null | undefined;
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, (n) => (n instanceof Element && n.matches(SKIP) ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT));
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    if (!(n instanceof Text) || n.data === '') continue;
    const own = n.parentElement?.closest(BLOCK);
    if (block !== undefined && own !== block) text += '\n';
    block = own;
    nodes.push({ node: n, at: text.length });
    text += n.data;
  }
  const place = (offset: number, end: boolean): [Text, number] => {
    let lo = 0, hi = nodes.length - 1;
    // The node an offset is in; an end that falls between two nodes belongs to the first of them.
    while (lo < hi) { const mid = (lo + hi + 1) >>> 1; if ((nodes[mid]?.at ?? 0) < offset + (end ? 0 : 1)) lo = mid; else hi = mid - 1; }
    const hit = nodes[lo] as { node: Text; at: number };
    return [hit.node, Math.min(offset - hit.at, hit.node.data.length)];
  };
  return foldMatches(text, term, max).map(([from, to]) => {
    const range = document.createRange();
    range.setStart(...place(from, false));
    range.setEnd(...place(to, true));
    return range;
  });
}

/** One conversation's marks. Several can be on screen: each adds and takes away only its own, on the two names the styles know. Setting
 *  them again touches only what changed: a growing answer sets them often, and each one touched is laid over the text anew. */
export function chatMarks(): { set(all: readonly Range[], now?: readonly Range[]): void; clear(): void } {
  const mine = new Map<string, ReadonlySet<Range>>();
  const put = (name: string, ranges: readonly Range[], priority: number) => {
    const reg = registry();
    if (!reg) return;
    const before = mine.get(name) ?? new Set<Range>();
    const next = new Set(ranges);
    let held = reg.get(name);
    for (const range of before) if (!next.has(range)) held?.delete(range);
    for (const range of next) {
      if (before.has(range)) continue;
      if (!held) { held = new Highlight() as unknown as Set<AbstractRange> & { priority?: number }; held.priority = priority; reg.set(name, held); }
      held.add(range);
    }
    if (held?.size === 0) reg.delete(name);
    mine.set(name, next);
  };
  const set = (all: readonly Range[], now: readonly Range[] = []) => { if (marksSupported()) { put(ALL, all, 0); put(NOW, now, 1); } };
  return { set, clear: () => set([]) };
}
