// The Agents list's folded groups are kept on the device: what is stored is read back, and nothing it does not know gets in.
import { describe, expect, it } from 'vitest';
import { parseFolded } from './foldedGroups';

describe('folded groups', () => {
  it('reads what it stored, each once', () => {
    expect(parseFolded(JSON.stringify({ v: 1, folded: ['~project:a', 'laptop', '~project:a'] }))).toEqual(['~project:a', 'laptop']);
  });
  it('leaves out anything it does not know', () => {
    for (const bad of [null, undefined, '', 'not json', 'null', '[]', '{"v":2,"folded":["a"]}', '{"v":1,"folded":{}}']) expect(parseFolded(bad)).toEqual([]);
    expect(parseFolded(JSON.stringify({ v: 1, folded: ['a', 3, null, '', 'x'.repeat(2000)] }))).toEqual(['a']);
  });
  it('keeps the newest 256', () => {
    const kept = parseFolded(JSON.stringify({ v: 1, folded: Array.from({ length: 300 }, (_, i) => `k${i}`) }));
    expect([kept.length, kept[0], kept.at(-1)]).toEqual([256, 'k44', 'k299']);
  });
});
