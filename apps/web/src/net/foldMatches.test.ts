import { describe, expect, it } from 'vitest';
import { searchFold } from '../searchFold';
import { foldMatches } from './foldMatches';

const found = (text: string, term: string) => foldMatches(text, term).map(([a, b]) => text.slice(a, b));

describe('foldMatches (t-16198)', () => {
  it('finds a term in any case, each match once, in the text as written', () => {
    expect(foldMatches('Basket, basket; BASKET', 'basket')).toEqual([[0, 6], [8, 14], [16, 22]]);
    expect(found('aaaa', 'aa')).toEqual(['aa', 'aa']);
    expect(foldMatches('aaaa', 'a', 2)).toHaveLength(2);
    expect(found('x', '  ')).toEqual([]);
    expect(found('basket', ' ask ')).toEqual(['ask']);
  });

  it('gives the characters as written where folding changes the length', () => {
    expect(found('İSTANBUL ve ısı', 'istanbul')).toEqual(['İSTANBUL']);
    expect(found('İSTANBUL ve ısı', 'isi')).toEqual(['ısı']);
    // An accent of its own goes with its letter, also at the end of the match.
    expect(found('cafe\u0301 au lait', 'cafe')).toEqual(['cafe\u0301']);
    expect(found('cafe\u0301 au lait', 'au')).toEqual(['au']);
    expect(found('e\u0301e\u0301', 'e')).toEqual(['e\u0301', 'e\u0301']);
    // A character that is two letters is in the match whole, though the term has one of them.
    expect(found('the ﬁle', 'file')).toEqual(['ﬁle']);
    expect(found('the ﬁle', 'il')).toEqual(['ﬁl']);
    expect(found('😀 total 😀 total', 'total')).toEqual(['total', 'total']);
    expect(found('ΟΔΟΣ', 'οδος')).toEqual(['ΟΔΟΣ']);
  });

  it('finds something exactly where a search over the folded text does', () => {
    for (const text of ['Çağrı ŞİFRE', 'ﬀ x', 'plain', 'Straße', '\u0301x', '한국어']) for (const term of ['sifre', 'cagri', 'f', 'x', 'plain', 'ss', 'ß', '한', 'zz'])
      expect(foldMatches(text, term).length > 0, `${text} / ${term}`).toBe(searchFold(text).includes(searchFold(term)));
  });
});
