// The window ships its UI font (ADR-0024 Amendment B, K1): two subsets of Inter Variable (scripts/vendor-font.sh), chosen by the
// unicode-range of their @font-face rules in app.css. This reads each woff2 file's character map and proves that every character the
// window's locales write is in the file whose range claims it, so a subset that lost a letter (Turkish ğ ş ı İ, say) or a symbol (→)
// cannot fall back to the system font unseen.
import { readdirSync, readFileSync } from 'node:fs';
import { brotliDecompressSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { readStyles } from './readStyles';

const appCss = readStyles();

type Face = { file: string; ranges: [number, number][] };

const faces = (): Face[] =>
  [...appCss.matchAll(/@font-face\s*{([^}]*)}/g)].map((m) => {
    const body = m[1] ?? '';
    const file = /url\('\.\/(fonts\/[^']+\.woff2)'\)/.exec(body)?.[1] ?? '';
    const ranges = (/unicode-range:([^;]+);/.exec(body)?.[1] ?? '').split(',').map((r) => {
      const [a, b] = r.trim().replace(/^U\+/i, '').split('-');
      const lo = parseInt(a ?? '', 16);
      return [lo, b ? parseInt(b, 16) : lo] as [number, number];
    });
    return { file, ranges };
  });

// WOFF2 (W3C, "WOFF File Format 2.0"): a 48-byte header, a table directory, then one Brotli stream holding the tables in directory
// order. Only `cmap` (known tag 0), `GSUB` (28) and `fvar` (47) are read; none is ever transformed, so their bytes are the sfnt tables as is.
const CMAP = 0;
const GSUB = 28;
const FVAR = 47;
const tableOf = (bytes: Buffer, want: number): DataView => {
  expect(bytes.toString('latin1', 0, 4)).toBe('wOF2');
  const numTables = bytes.readUInt16BE(12);
  const compressed = bytes.readUInt32BE(20);
  let p = 48;
  const base128 = () => {
    let v = 0;
    for (let i = 0; i < 5; i += 1) {
      const b = bytes[p++] ?? 0;
      v = v * 128 + (b & 0x7f);
      if (!(b & 0x80)) return v;
    }
    throw new Error('bad UIntBase128');
  };
  const tables: { tag: number; length: number }[] = [];
  for (let i = 0; i < numTables; i += 1) {
    const flags = bytes[p++] ?? 0;
    const tag = flags & 0x3f;
    if (tag === 63) p += 4;
    const version = flags >> 6;
    const orig = base128();
    // glyf (10) and loca (11) are transformed at version 0; every other table only at a version other than 0.
    const transformed = tag === 10 || tag === 11 ? version === 0 : version !== 0;
    tables.push({ tag, length: transformed ? base128() : orig });
  }
  const data = brotliDecompressSync(bytes.subarray(p, p + compressed));
  let at = 0;
  for (const t of tables) {
    if (t.tag === want) return new DataView(data.buffer, data.byteOffset + at, t.length);
    at += t.length;
  }
  throw new Error(`no table ${want}`);
};
const cmapOf = (bytes: Buffer): DataView => tableOf(bytes, CMAP);

// The Unicode subtable of a cmap (format 4 or 12) as a lookup: the glyph id of a code point, 0 when the font lacks it.
const glyphOf = (cmap: DataView): ((cp: number) => number) => {
  const n = cmap.getUint16(2);
  const subs: number[] = [];
  for (let i = 0; i < n; i += 1) {
    const platform = cmap.getUint16(4 + i * 8);
    const encoding = cmap.getUint16(6 + i * 8);
    if (platform === 0 || (platform === 3 && (encoding === 1 || encoding === 10))) subs.push(cmap.getUint32(8 + i * 8));
  }
  for (const off of subs) {
    const format = cmap.getUint16(off);
    if (format === 12) {
      const groups = cmap.getUint32(off + 12);
      return (cp) => {
        for (let g = 0; g < groups; g += 1) {
          const s = cmap.getUint32(off + 16 + g * 12);
          const e = cmap.getUint32(off + 20 + g * 12);
          if (cp >= s && cp <= e) return cmap.getUint32(off + 24 + g * 12) + (cp - s);
        }
        return 0;
      };
    }
  }
  for (const off of subs) {
    if (cmap.getUint16(off) !== 4) continue;
    const segs = cmap.getUint16(off + 6) / 2;
    const ends = off + 14;
    const starts = ends + segs * 2 + 2;
    const deltas = starts + segs * 2;
    const ranges = deltas + segs * 2;
    return (cp) => {
      for (let s = 0; s < segs; s += 1) {
        if (cp > cmap.getUint16(ends + s * 2)) continue;
        const start = cmap.getUint16(starts + s * 2);
        if (cp < start) return 0;
        const ro = cmap.getUint16(ranges + s * 2);
        if (ro === 0) return (cp + cmap.getInt16(deltas + s * 2)) & 0xffff;
        const g = cmap.getUint16(ranges + s * 2 + ro + (cp - start) * 2);
        return g === 0 ? 0 : (g + cmap.getInt16(deltas + s * 2)) & 0xffff;
      }
      return 0;
    };
  }
  throw new Error('no Unicode cmap subtable');
};
const hasGlyph = (cmap: DataView): ((cp: number) => boolean) => {
  const of = glyphOf(cmap);
  return (cp) => of(cp) !== 0;
};

// The glyphs a GSUB feature substitutes (OpenType "GSUB": FeatureList, LookupList, single substitution type 1, through extension type 7):
// the union of the coverage tables of its lookups' subtables.
const substitutedBy = (gsub: DataView, feature: string): Set<number> => {
  const out = new Set<number>();
  const features = gsub.getUint16(6);
  const lookups = gsub.getUint16(8);
  const coverage = (at: number) => {
    const format = gsub.getUint16(at);
    const n = gsub.getUint16(at + 2);
    for (let i = 0; i < n; i += 1) {
      if (format === 1) out.add(gsub.getUint16(at + 4 + i * 2));
      else for (let g = gsub.getUint16(at + 4 + i * 6); g <= gsub.getUint16(at + 6 + i * 6); g += 1) out.add(g);
    }
  };
  const subtable = (type: number, at: number) => {
    if (type === 7) subtable(gsub.getUint16(at + 2), at + gsub.getUint32(at + 4));
    else if (type === 1) coverage(at + gsub.getUint16(at + 2));
    else throw new Error(`${feature}: lookup type ${type} is not read here`);
  };
  for (let i = 0; i < gsub.getUint16(features); i += 1) {
    const rec = features + 2 + i * 6;
    if (String.fromCharCode(...[0, 1, 2, 3].map((k) => gsub.getUint8(rec + k))) !== feature) continue;
    const table = features + gsub.getUint16(rec + 4);
    for (let j = 0; j < gsub.getUint16(table + 2); j += 1) {
      const lookup = lookups + gsub.getUint16(lookups + 2 + gsub.getUint16(table + 4 + j * 2) * 2);
      for (let s = 0; s < gsub.getUint16(lookup + 4); s += 1) subtable(gsub.getUint16(lookup), lookup + gsub.getUint16(lookup + 6 + s * 2));
    }
  }
  return out;
};

describe('the shipped UI font', () => {
  const list = faces();

  it('is two Inter Variable subsets, Latin and Latin Extended, from the bundle', () => {
    expect(list.map((f) => f.file)).toEqual(['fonts/inter-latin.woff2', 'fonts/inter-latin-ext.woff2']);
    expect([...appCss.matchAll(/font-family: 'Inter Variable';/g)]).toHaveLength(2);
    expect(appCss).not.toMatch(/@font-face[^}]*url\((['"])?https?:/);
  });

  it('has every character the locales write in the file whose range claims it (Turkish ğ ş ı İ and → included)', () => {
    const fonts = list.map((f) => ({ ...f, has: hasGlyph(cmapOf(readFileSync(`src/design/${f.file}`))) }));
    // tui.ftl is the terminal client's: its text is drawn by the person's terminal font, never by these files (its "★ Leader", t-11227).
    const ftl = readdirSync('../../locales').flatMap((lang) =>
      readdirSync(`../../locales/${lang}`).filter((f) => f.endsWith('.ftl') && f !== 'tui.ftl').map((f) => readFileSync(`../../locales/${lang}/${f}`, 'utf8')));
    // Inter draws no ▸ and no ⋯: those two fall back to the system font, and nothing else may.
    const outside = new Set(['▸', '⋯']);
    const used = new Set([...ftl.join('')].filter((ch) => (ch.codePointAt(0) ?? 0) >= 0x20 && !outside.has(ch)));
    expect(used.has('ğ') && used.has('İ') && used.has('→')).toBe(true);
    const missing = [...used, ...'ğĞşŞıİöÖüÜçÇ€…–—’“”·×'].filter((ch) => {
      const cp = ch.codePointAt(0) ?? 0;
      const face = fonts.find((f) => f.ranges.some(([a, b]) => cp >= a && cp <= b));
      return !face?.has(cp);
    });
    expect(missing).toEqual([]);
  });

  it('has the letters of languages beyond the locales, and claims no letter only phonetic writing uses (t-16249)', () => {
    const [, ext] = list.map((f) => ({ ...f, has: hasGlyph(cmapOf(readFileSync(`src/design/${f.file}`))) }));
    const claimed = (ch: string) => ext?.ranges.some(([a, b]) => (ch.codePointAt(0) ?? 0) >= a && (ch.codePointAt(0) ?? 0) <= b) ?? false;
    // Azerbaijani, Vietnamese, Polish, Czech, Romanian, Hausa, Ewe, Akan, Dagbani and Fula.
    for (const ch of 'ƏəğşİơƯạệộữỹẠỸłąęřůšțșƁɓƊɗƘƙƝɲƉɖƐɛƔɣŊŋƆɔƲʋƑƒʒ') expect(claimed(ch) && ext?.has(ch.codePointAt(0) ?? 0), ch).toBe(true);
    for (const ch of 'ɐɑɒɕɘɚɟɥɯɹɻʁʃʌʍʎʔʕᴀᶠ') expect(claimed(ch), ch).toBe(false);
  });

  // The body sets `tabular-nums` so counts do not jitter. Inter's `tnum` also made the space, the hyphen and the other punctuation
  // figure-wide ("login - fix", S7); scripts/vendor-font-tnum.py keeps it to the digits.
  it('makes only the digits tabular: a hyphen, a space and the punctuation keep their own widths', () => {
    for (const f of list) {
      const bytes = readFileSync(`src/design/${f.file}`);
      const glyph = glyphOf(cmapOf(bytes));
      const tabular = substitutedBy(tableOf(bytes, GSUB), 'tnum');
      const chars = new Set<number>();
      for (const [a, b] of f.ranges) for (let cp = a; cp <= Math.min(b, a + 0x3ff); cp += 1) if (tabular.has(glyph(cp))) chars.add(cp);
      const shown = [...chars].map((cp) => String.fromCodePoint(cp)).join('');
      expect(shown.replace(/[0-9]/g, ''), f.file).toBe('');
      if (f.file.endsWith('inter-latin.woff2')) expect(shown, f.file).toBe('0123456789');
    }
  });

  // The files hold the weights 400 to 900 only (t-15599, 32 kB less): a lighter text would silently be drawn at 400.
  it('holds the weights its rules name, and no style asks for a lighter one', () => {
    const rules = [...appCss.matchAll(/@font-face\s*{([^}]*)}/g)].map((m) => /font-weight: (\d+) (\d+);/.exec(m[1] ?? '')?.slice(1).map(Number));
    expect(rules).toEqual(list.map((f) => {
      const fvar = tableOf(readFileSync(`src/design/${f.file}`), FVAR);
      const axis = fvar.getUint16(4);
      expect([fvar.getUint16(8), fvar.getUint32(axis)]).toEqual([1, 0x77676874]); // one axis, `wght`
      return [fvar.getInt32(axis + 4) / 65536, fvar.getInt32(axis + 12) / 65536];
    }));
    expect(rules[0]).toEqual([400, 900]);
    const sources = readdirSync('src', { recursive: true, encoding: 'utf8' }).filter((f) => /\.(css|tsx?)$/.test(f) && !/\.test\.tsx?$/.test(f));
    const lighter = sources.filter((f) =>
      /font-weight:\s*[123]\d\d\b(?!\s+\d)|fontWeight:\s*'?[123]\d\d\b|\bfont-(?:thin|extralight|light)\b|\bfont-\[[123]\d\d\]|font-weight:\s*lighter/.test(readFileSync(`src/${f}`, 'utf8')));
    expect(lighter).toEqual([]);
  });

  it('can tell a letter the font lacks', () => {
    const latin = list[0];
    expect(latin).toBeDefined();
    const has = hasGlyph(cmapOf(readFileSync(`src/design/${latin?.file ?? ''}`)));
    expect(has(0x41)).toBe(true);
    expect(has(0x4e00)).toBe(false);
  });
});
