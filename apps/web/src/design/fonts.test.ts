// The window ships its UI font (ADR-0024 Amendment B, K1): two subsets of Inter Variable (scripts/vendor-font.sh), chosen by the
// unicode-range of their @font-face rules in app.css. This reads each woff2 file's character map and proves that every character the
// window's locales write is in the file whose range claims it, so a subset that lost a letter (Turkish ğ ş ı İ, say) or a symbol (→)
// cannot fall back to the system font unseen.
import { readdirSync, readFileSync } from 'node:fs';
import { brotliDecompressSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';

const appCss = readFileSync('src/design/app.css', 'utf8').replace(/\r\n/g, '\n');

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
// order. Only `cmap` is read; it is never transformed, so its bytes are the sfnt table as is.
const cmapOf = (bytes: Buffer): DataView => {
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
    if (t.tag === 0) return new DataView(data.buffer, data.byteOffset + at, t.length);
    at += t.length;
  }
  throw new Error('no cmap');
};

// The Unicode subtable of a cmap (format 4 or 12) as a lookup.
const hasGlyph = (cmap: DataView): ((cp: number) => boolean) => {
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
          if (cp >= s && cp <= e) return cmap.getUint32(off + 24 + g * 12) + (cp - s) !== 0;
        }
        return false;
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
        if (cp < start) return false;
        const ro = cmap.getUint16(ranges + s * 2);
        if (ro === 0) return ((cp + cmap.getInt16(deltas + s * 2)) & 0xffff) !== 0;
        return cmap.getUint16(ranges + s * 2 + ro + (cp - start) * 2) !== 0;
      }
      return false;
    };
  }
  throw new Error('no Unicode cmap subtable');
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
    const ftl = readdirSync('../../locales').flatMap((lang) =>
      readdirSync(`../../locales/${lang}`).filter((f) => f.endsWith('.ftl')).map((f) => readFileSync(`../../locales/${lang}/${f}`, 'utf8')));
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

  it('can tell a letter the font lacks', () => {
    const latin = list[0];
    expect(latin).toBeDefined();
    const has = hasGlyph(cmapOf(readFileSync(`src/design/${latin?.file ?? ''}`)));
    expect(has(0x41)).toBe(true);
    expect(has(0x4e00)).toBe(false);
  });
});
