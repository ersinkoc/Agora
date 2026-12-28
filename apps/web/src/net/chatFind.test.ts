import { describe, expect, it, vi } from 'vitest';
import type { ChatLine } from './chat';
import { chatFinder, currentHit, shownFor, stepHit } from './chatFind';
import { transcript, windowed, type TranscriptItem } from './transcript';

const fold = vi.hoisted(() => ({ calls: 0 }));
vi.mock('../searchFold', async (real) => {
  const m = await real<typeof import('../searchFold')>();
  return { ...m, searchFold: (s: string) => { fold.calls += 1; return m.searchFold(s); } };
});

const l = (id: number, over: Partial<ChatLine> = {}): ChatLine => ({ id, atMs: 0, role: 'agent', kind: 'text', text: '', path: '', ...over });
const talk = (): ChatLine[] => [
  l(1, { role: 'user', text: 'Why is the coupon applied twice?' }), l(2, { kind: 'thought', text: 'coupon?' }), l(3, { kind: 'tool', text: '{"tool":"Read","arguments":{"file_path":"coupon.ts"}}' }),
  l(4, { text: 'The COU' }), l(5, { text: 'PON is taken off in two places.' }), l(6, { role: 'user', text: 'İade ekranı?' }), l(7, { text: 'Same there.' }),
];
const ids = (items: readonly TranscriptItem[], q: string) => chatFinder()(items, q).map((h) => h.id);

describe('hits', () => {
  it('are the questions and answers that hold the words, an answer whose chunks split a word included; never a step, a thought or nothing typed', () => {
    const items = transcript(talk());
    expect(ids(items, ' coupon ')).toEqual(['u1', 'r4']);
    expect(ids(items, 'nowhere')).toEqual([]);
    expect(ids(items, '  ')).toEqual([]);
    const hit = chatFinder()(items, 'same')[0];
    expect(items[hit?.at ?? -1]?.id).toBe(hit?.id);
  });
  it('compare as every search of the window does, and leave out a prompt that still waits', () => {
    expect(ids(transcript(talk()), 'iade ekrani')).toEqual(['u6']);
    expect(ids(transcript([...talk(), l(8, { role: 'user', text: 'coupon again', queued: true })]), 'coupon')).toEqual(['u1', 'r4']);
  });
  it('find an answer by its words as they read, formatting or not, and by what was written; a question only as written', () => {
    const text = '**Note:** the `needle`s are [in the box](https://x.test/tray), ~~not~~ here';
    const items = transcript([l(1, { role: 'user', text: 'a **bold** word' }), l(2, { text })]);
    for (const q of ['note: the needles', 'in the box, not here', '`needle`', 'x.test/tray']) expect(ids(items, q), q).toEqual(['r2']);
    expect(ids(items, 'a bold')).toEqual([]);
    expect(ids(items, '**bold')).toEqual(['u1']);
  });
  it('fold each message once: the next key folds only what was typed, and an answer that grew folds itself alone', () => {
    const find = chatFinder(), lines = talk(), items = transcript(lines);
    find(items, 'c');
    fold.calls = 0;
    expect(find(items, 'co')).toHaveLength(2);
    expect(fold.calls).toBe(1);
    fold.calls = 0;
    expect(find(transcript([...lines, l(8, { text: ' And the coupon too.' })]), 'coupon').map((h) => h.id)).toEqual(['u1', 'r4', 'r7']);
    expect(fold.calls).toBe(2);
  });
});

describe('the current hit', () => {
  const hits = [{ id: 'a', at: 2 }, { id: 'b', at: 10 }, { id: 'c', at: 40 }];
  it('starts at the last one at or above the reader, the first when all are below, the newest when the place is not known', () => {
    expect(currentHit(hits, undefined, 25)).toBe(1);
    expect(currentHit(hits, undefined, 10)).toBe(1);
    expect(currentHit(hits, undefined, 0)).toBe(0);
    expect(currentHit(hits)).toBe(2);
    expect(currentHit([], 'a', 3)).toBe(-1);
  });
  it('stays on its message when others arrive before or after it, and is chosen again when it no longer matches', () => {
    expect(currentHit([{ id: 'z', at: 0 }, ...hits], 'b', 99)).toBe(2);
    expect(currentHit(hits, 'gone', 11)).toBe(1);
  });
  it('goes round at both ends', () => {
    expect([stepHit(2, 1, 3), stepHit(0, -1, 3), stepHit(1, 1, 3), stepHit(-1, 1, 0)]).toEqual([0, 2, 2, -1]);
  });
});

describe('drawing far enough for a hit', () => {
  it('draws no more for one that is drawn, and whole pages up to a few before one that is not', () => {
    expect(shownFor(1000, 950, 120, 120)).toBe(120);
    expect(shownFor(1000, 883, 120, 120)).toBe(120); // 880 is the first drawn
    expect(shownFor(1000, 882, 120, 120)).toBe(240);
    expect(shownFor(1000, 0, 120, 120)).toBe(1080);
    expect(shownFor(50, 0, 120, 120)).toBe(120);
  });
  it('agrees with what the log draws, for every place', () => {
    const items = Array.from({ length: 700 }, (_, i) => i);
    for (let at = 0; at < items.length; at++) expect(windowed(items, shownFor(items.length, at, 120, 120)).items).toContain(at);
  });
});
