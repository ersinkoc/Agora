import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import type { ChatLine } from './chat';
import { type KeptQuestions, questionAt, questions, typedNotice } from './chatQuestions';
import { transcript } from './transcript';

const line = (id: number, over: Partial<ChatLine> = {}): ChatLine => ({ id, atMs: id * 1000, role: 'user', kind: 'text', text: `q ${id}`, path: '', ...over });

describe('your questions (t-16198)', () => {
  it('lists what the person said, oldest first, and not what waits or what the agent said', () => {
    const items = transcript([line(1), line(2, { role: 'agent', text: 'an answer' }), line(3), line(4, { queued: true })]);
    expect(questions(items).map((q) => [q.id, q.text, q.atMs])).toEqual([['u1', 'q 1', 1000], ['u3', 'q 3', 3000]]);
  });

  it('leaves out the line the machine types about waiting messages, in the words the machine has, and nothing that only quotes it', () => {
    const rust = readFileSync('../../crates/agora-node/src/mesh_notice.rs', 'utf8');
    const typed = ['fn text() -> String {', 'fn short_text() -> String {'].map((fn) => /"(\[\{\}\] [^"]+)"/.exec(rust.slice(rust.indexOf(fn)))?.[1]?.replace('{}', 'Name') ?? '');
    expect(typed[0]).toContain('waiting');
    expect(typed[1]).not.toBe(typed[0]);
    for (const text of typed) {
      expect(typedNotice(text)).toBe(true);
      expect(questions(transcript([line(1), line(2, { text }), line(3, { text: `${text} What is this?` })])).map((q) => q.id)).toEqual(['u1', 'u3']);
    }
  });

  it('shows the first words on one line, hidden characters written out, and says how many images there were', () => {
    const images = [{ id: 'aa'.repeat(16), mime: 'image/png' as const, size: 1 }];
    const [a, b, c] = questions(transcript([line(1, { text: '\n  fix\n\tthe\u202e total ' }), line(2, { text: 'x'.repeat(1_000_000) }), line(3, { text: '', images })]));
    expect(a?.text).toBe('fix the\\u{202e} total');
    expect(Array.from(b?.text ?? '')).toHaveLength(160);
    expect(b?.text.endsWith('…')).toBe(true);
    expect(c).toMatchObject({ text: '', images: 1 });
  });

  it('keeps a question the same object while its entry is', () => {
    const lines = [line(1), line(2, { role: 'agent' })];
    const kept: KeptQuestions = new WeakMap();
    const before = questions(transcript(lines), kept);
    const after = questions(transcript([...lines, line(3)]), kept);
    expect(after[0]).toBe(before[0]);
    expect(after).toHaveLength(2);
  });

  it('says which question a place belongs to', () => {
    expect([-5, 0, 99, 100, 5000].map((y) => questionAt([0, 100, 200], y))).toEqual([-1, 0, 0, 1, 2]);
    expect(questionAt([], 3)).toBe(-1);
  });
});
