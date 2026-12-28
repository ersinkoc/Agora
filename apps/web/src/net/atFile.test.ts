import { describe, expect, it } from 'vitest';
import { applyFile, atQuery, fileChoices, fromRoot, insidePath, saidFiles, type AtQuery, type FileChoice } from './atFile';
import type { ChatLine } from './chat';
import type { FileItem } from './files';

const l = (id: number, over: Partial<ChatLine>): ChatLine => ({ id, atMs: 0, role: 'agent', kind: 'tool', text: '', path: '', ...over });
const f = (name: string, over: Partial<FileItem> = {}): FileItem => ({ name, isDir: false, size: 1, ...over });
const ask = (text: string) => atQuery(text, text.length);
const q = (text: string) => ask(text) as AtQuery;

describe('the "@" word at the caret', () => {
  it('opens at the start of a word, with the folder and the name typed so far', () => {
    expect(ask('@')).toEqual({ start: 0, dir: '', name: '' });
    expect(ask('see @tot')).toEqual({ start: 4, dir: '', name: 'tot' });
    expect(ask('see (@src/cart/to')).toEqual({ start: 5, dir: 'src/cart', name: 'to' });
    expect(ask('a\n@src/')).toEqual({ start: 2, dir: 'src', name: '' });
    expect(ask('see @"my notes/pl')).toEqual({ start: 4, dir: 'my notes', name: 'pl' });
  });
  it('is not an address, a finished word, a closed quote or text without it', () => {
    for (const text of ['me@example.com', '@src/a.ts ', '@"a b.ts"', 'plain', '']) expect(ask(text), text).toBeUndefined();
    expect(atQuery('@src', 0)).toBeUndefined();
    expect(atQuery('@src/cart more', 4)).toEqual({ start: 0, dir: '', name: 'src' });
  });
  it('reads only the end of a long text, so a pasted one costs nothing at each key', () => {
    const paste = `${'(@'.repeat(32_768)}"`;
    const from = performance.now();
    expect(ask(`${paste}\nsee @tot`)).toEqual({ start: paste.length + 5, dir: '', name: 'tot' });
    ask(paste);
    // Two seconds each before the limit; the bound is wide, for a busy machine.
    expect(performance.now() - from).toBeLessThan(500);
    // An address whose "@" is the first character looked at is still an address.
    expect(ask(`me@${'x'.repeat(999)}`)).toBeUndefined();
  });
  it('names no folder to read outside the workspace', () => {
    for (const text of ['@/', '@/etc', '@/etc/', '@../', '@src/../../x', '@C:/Users/', '@./', '@~/../a/']) expect(q(text).dir, text).toBeUndefined();
    expect(fileChoices(q('@../'), ['a.ts'], [f('b')])).toEqual([]);
  });
});

describe('paths', () => {
  it('are kept only when they stay inside and can stand in the box', () => {
    expect(['a', 'src/a b.ts', '.env'].every(insidePath)).toBe(true);
    for (const p of ['', '/a', 'a//b', 'a/../b', './a', 'C:/a', 'a"b', 'a\nb', 'a\u202eb', 'a\u200bb', 'a\u0007b']) expect(insidePath(p), JSON.stringify(p)).toBe(false);
  });
  it('lose the workspace\'s root, on Windows with either slash and any case', () => {
    expect(fromRoot('/w/shop/src/a.ts', '/w/shop')).toBe('src/a.ts');
    expect(fromRoot('/w/shop/src/a.ts', '/w/shop/')).toBe('src/a.ts');
    expect(fromRoot('/w/shop2/a.ts', '/w/shop')).toBeUndefined();
    expect(fromRoot('/w/shopping/a.ts', '/w/shop')).toBeUndefined();
    expect(fromRoot('/W/shop/a.ts', '/w/shop')).toBeUndefined();
    expect(fromRoot('./src/a.ts')).toBe('src/a.ts');
    expect(fromRoot('C:\\w\\Shop\\src\\a.ts', 'c:\\w\\shop')).toBe('src/a.ts');
    expect(fromRoot('src\\a.ts', 'C:\\w')).toBe('src/a.ts');
    expect(fromRoot('D:\\x\\a.ts', 'C:\\w')).toBeUndefined();
    expect(fromRoot('odd\\name', '/w')).toBe('odd\\name');
  });
  it('the conversation names come latest first, each once, from changes and from the files a step touched', () => {
    const lines = [l(1, { locations: [{ path: '/w/a.ts', line: 1 }, { path: '/w/b.ts', line: 0 }] }), l(2, { kind: 'diff', path: 'c.ts' }), l(3, { locations: [{ path: '/w/a.ts', line: 9 }, { path: '/etc/hosts', line: 1 }] }), l(4, { role: 'user', kind: 'text', text: 'see', locations: [{ path: 'x.ts', line: 1 }] })];
    expect(saidFiles(lines, '/w')).toEqual(['a.ts', 'c.ts', 'b.ts']);
  });
});

describe('what the menu offers', () => {
  const top = [f('src', { isDir: true }), f('tests', { isDir: true }), f('.git', { isDir: true }), f('total.md'), f('.env', { secret: true }), f('subtotal.md'), f('key.pem', { secret: true })];
  it('is the conversation\'s files first, then the folder, names that start with the word before names that hold it', () => {
    expect(fileChoices(q('@tot'), ['src/cart/total.ts', 'src/line.ts'], top)).toEqual([
      { path: 'src/cart/total.ts', isDir: false, said: true }, { path: 'total.md', isDir: false }, { path: 'subtotal.md', isDir: false }]);
    expect(fileChoices(q('@src/cart/'), ['src/cart/total.ts', 'src/line.ts'], undefined).map((c) => c.path)).toEqual(['src/cart/total.ts']);
    expect(fileChoices(q('@TOT'), [], top)).toHaveLength(2);
  });
  it('never offers a private file, from either source, and a dotted name only for a dot', () => {
    expect(fileChoices(q('@'), ['key.pem'], top).map((c) => c.path)).toEqual(['src', 'tests', 'total.md', 'subtotal.md']);
    expect(fileChoices(q('@.'), [], top).map((c) => c.path)).toEqual(['.git', 'total.md', 'subtotal.md']);
  });
  it('drops a name that could not stand in the box, and shows each path once', () => {
    expect(fileChoices(q('@'), ['a.ts'], [f('a.ts'), f('b\u202e.ts'), f('c"d')])).toEqual([{ path: 'a.ts', isDir: false, said: true }]);
  });
  it('keeps room for the folder beside a long conversation, and fills the menu when either is short', () => {
    const said = Array.from({ length: 20 }, (_, i) => `s${i}.ts`), many = Array.from({ length: 20 }, (_, i) => f(`t${i}.ts`));
    const both = fileChoices(q('@'), said, many);
    expect([both.filter((c) => c.said).length, both.length]).toEqual([4, 8]);
    expect(fileChoices(q('@'), said, many.slice(0, 2)).filter((c) => c.said)).toHaveLength(6);
    expect(fileChoices(q('@'), said, undefined)).toHaveLength(8);
    expect(fileChoices(q('@'), said.slice(0, 1), many)).toHaveLength(8);
  });
});

describe('what choosing puts in the box', () => {
  const file: FileChoice = { path: 'src/total.ts', isDir: false }, dir: FileChoice = { path: 'src', isDir: true };
  const put = (text: string, c: FileChoice, caret = text.length) => { const r = applyFile(text, caret, atQuery(text, caret) as AtQuery, c); return `${r.text.slice(0, r.caret)}|${r.text.slice(r.caret)}`; };
  it('replaces only the word: a file and a space, or a folder that the menu goes on in', () => {
    expect(put('see @tot', file)).toBe('see @src/total.ts |');
    expect(put('see @s', dir)).toBe('see @src/|');
    expect(ask('see @src/')).toEqual({ start: 4, dir: 'src', name: '' });
  });
  it('keeps what stands after it, the rest of the word it was in excepted', () => {
    expect(put('see @tot now', file, 6)).toBe('see @src/total.ts |now');
    expect(put('see @tot\nnext', file, 8)).toBe('see @src/total.ts |\nnext');
  });
  it('quotes a name with a space, open while it is a folder and closed at the file', () => {
    const notes: FileChoice = { path: 'my notes', isDir: true }, plan: FileChoice = { path: 'my notes/plan.md', isDir: false };
    expect(put('@my', notes)).toBe('@"my notes/|');
    expect(put('@"my notes/pl', plan)).toBe('@"my notes/plan.md" |');
    expect(put('@"my notes/pl" too', plan, 13)).toBe('@"my notes/plan.md" |too');
  });
  it('leaves the menu closed after a file', () => {
    const r = applyFile('@t', 2, q('@t'), file);
    expect(atQuery(r.text, r.caret)).toBeUndefined();
  });
});
