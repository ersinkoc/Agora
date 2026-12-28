import type { TranscriptItem } from './transcript';
import { visibleText } from './untrustedText';

/** One thing the person said in a conversation, to go to it: its entry, its first words on one line, when, and how many images it had. */
export interface Question { id: string; text: string; atMs: number; images: number }

const WORDS = 160;
/** The two fixed lines the machine types into an idle terminal agent whose inbox has messages (ADR-0147; the words are
 *  crates/agora-node/src/mesh_notice.rs, compared by this file's test). Its session file keeps them as something the person said, so only
 *  the words tell: the whole message must be one of them. A chat agent's conversation has them as notices, never as the person's. */
const TYPED_NOTICE = /^\[[^\]]{1,40}\] (?:New messages are waiting in your inbox\. Read them with the agora-mesh inbox tool\.|Read your agora-mesh inbox\.)$/;
export const typedNotice = (text: string): boolean => text.length < 200 && TYPED_NOTICE.test(text.trim());

const oneLine = (raw: string): string => {
  // Only as much as can show is looked at: a pasted log of a megabyte is one of these too.
  const chars = Array.from(visibleText(raw.trimStart().slice(0, WORDS * 4)).replace(/\s+/g, ' ').trim());
  return chars.length > WORDS ? `${chars.slice(0, WORDS - 1).join('')}…` : chars.join('');
};

/** What a view keeps between two lists, so an unchanged question stays the same object; it goes with the view. */
export type KeptQuestions = WeakMap<object, Question>;
/** The person's own questions among a conversation's items, oldest first (t-16198). One still waiting behind the turn is not in the
 *  conversation yet, and the machine's own line about waiting messages is nobody's question. With the same `kept`, a question whose entry did not change is the same object: a list draws only what is new. */
export function questions(items: readonly TranscriptItem[], kept: KeptQuestions = new WeakMap()): Question[] {
  const out: Question[] = [];
  for (const item of items) {
    if (item.kind !== 'user' || item.line.queued || typedNotice(item.line.text)) continue;
    let q = kept.get(item.line);
    if (!q) { q = { id: item.id, text: oneLine(item.line.text), atMs: item.line.atMs, images: item.line.images?.length ?? 0 }; kept.set(item.line, q); }
    out.push(q);
  }
  return out;
}

/** The question a place in the conversation belongs to: the last one at or before it, from the places' tops in reading order. */
export function questionAt(tops: readonly number[], line: number): number {
  let lo = 0, hi = tops.length;
  while (lo < hi) { const mid = (lo + hi) >>> 1; if ((tops[mid] as number) <= line) lo = mid + 1; else hi = mid; }
  return lo - 1;
}
