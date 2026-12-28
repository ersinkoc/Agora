import { searchFold } from '../searchFold';
import type { TranscriptItem } from './transcript';

// Search inside a conversation, over the messages this window holds: what the person asked and what the agent answered, as History's own
// search reads them (a prompt that still waits is not one of them). Pure: nothing here asks the machine or draws.

/** One message that matches: its item's id and its place in the whole conversation (drawn or not). */
export interface FindHit { id: string; at: number }

const wordsOf = (item: TranscriptItem): string | undefined => (item.kind === 'reply' ? item.text
  : item.kind === 'user' && !item.line.queued ? item.line.text : undefined);

/** An answer's words as they read once drawn, without the signs of its formatting: "**Note:** see" is found by "note: see". */
const asRead = (text: string): string => text.replace(/!?\[([^\]\n]*)\]\([^)\n]*\)/g, '$1').replace(/\*+|~~|__|`+/g, '');
/** What is compared: the message as written (a link's address is found too) and, for an answer, as it reads. */
const folded = (item: TranscriptItem, text: string): string => {
  const read = item.kind === 'reply' ? asRead(text) : text;
  return read === text ? searchFold(text) : `${searchFold(text)}\n${searchFold(read)}`;
};

/** A search that keeps each message's folded text while the message is the same, so a key press compares and folds nothing again, and an
 *  answer that grows folds only itself. One per open search: it forgets the messages that are gone each time it looks. */
export function chatFinder(): (items: readonly TranscriptItem[], query: string) => FindHit[] {
  let known = new Map<string, { text: string; folded: string }>();
  let last: readonly TranscriptItem[] | undefined;
  return (items, query) => {
    const term = searchFold(query.trim());
    if (!term) return [];
    if (items !== last) {
      const next = new Map<string, { text: string; folded: string }>();
      for (const item of items) {
        const text = wordsOf(item);
        if (text === undefined) continue;
        const had = known.get(item.id);
        next.set(item.id, had && had.text === text ? had : { text, folded: folded(item, text) });
      }
      known = next;
      last = items;
    }
    const hits: FindHit[] = [];
    items.forEach((item, at) => { if (known.get(item.id)?.folded.includes(term)) hits.push({ id: item.id, at }); });
    return hits;
  };
}

/** Which hit is the current one, as an index into `hits`; -1 with none. The hit the person was on stays current while it still matches,
 *  whatever arrived or was loaded meanwhile. Otherwise the last one at or above `from` (the message the reader is at), so a search never
 *  throws the reader down the conversation; with none above, the first; without `from`, the newest. */
export function currentHit(hits: readonly FindHit[], id?: string, from?: number): number {
  const kept = id === undefined ? -1 : hits.findIndex((h) => h.id === id);
  if (kept >= 0 || hits.length === 0) return kept;
  if (from === undefined) return hits.length - 1;
  for (let i = hits.length - 1; i >= 0; i--) if ((hits[i] as FindHit).at <= from) return i;
  return 0;
}

/** The next hit (`1`, newer) or the one before (`-1`), round at both ends. */
export const stepHit = (at: number, by: 1 | -1, count: number): number => (count === 0 ? -1 : (at + by + count) % count);

/** How many of the newest items must be drawn for the one at `at` to be on screen with a few before it, given that `shown` are drawn now:
 *  never fewer than now, and in whole pages, so steps through nearby hits do not each draw again. */
export function shownFor(total: number, at: number, shown: number, page: number, before = 3): number {
  const need = total - Math.max(0, at - before);
  return need <= shown ? shown : shown + Math.ceil((need - shown) / page) * page;
}
