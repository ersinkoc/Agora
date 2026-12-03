import { describe, expect, it } from 'vitest';
import { afterEach, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { clipboardOffer, isPictographic, MAX_OFFER, OFFER_GAP_MS, OfferGate, offerLines, PICTOGRAPHIC_RANGES, sanitizePaste, showableText } from './clipboard';
import { LINK_FEATURES, openLink, safeLink } from './links';

describe('links a program can put on text', () => {
  it('opens only web addresses', () => {
    expect(safeLink('https://example.com/a?b=1')).toBe('https://example.com/a?b=1');
    expect(safeLink('http://localhost:3000')).toBe('http://localhost:3000/');
    for (const bad of ['javascript:alert(1)', 'data:text/html,x', 'file:///etc/passwd', 'ssh://host', 'vbscript:x', '//example.com', 'example.com', '', 'https://user:pw@example.com/', 'JaVaScRiPt:alert(1)']) expect(safeLink(bad), bad).toBeUndefined();
  });
  it('refuses an address that is far too long', () => {
    expect(safeLink(`https://example.com/${'a'.repeat(3000)}`)).toBeUndefined();
  });
});

describe('OSC 52 clipboard offers', () => {
  const b64 = (s: string) => { let bin = ''; for (const b of new TextEncoder().encode(s)) bin += String.fromCharCode(b); return btoa(bin); };
  it('decodes what a program offers', () => {
    expect(clipboardOffer(`c;${b64('hello')}`)).toBe('hello');
    expect(clipboardOffer(`;${b64('héllo ✓')}`)).toBe('héllo ✓');
    expect(clipboardOffer(`pc;${b64('x')}`)).toBe('x');
  });
  it('never answers a read request and drops anything malformed', () => {
    for (const bad of ['c;?', 'c;', 'c', 'c;!!!', 'c;%%%%', `c;${btoa('\xff\xfe')}`]) expect(clipboardOffer(bad), bad).toBeUndefined();
  });
  it('keeps line breaks and tabs (#1263), with \\r\\n as one line break', () => {
    expect(clipboardOffer(`c;${b64('a\nb')}`)).toBe('a\nb');
    expect(clipboardOffer(`c;${b64('a\tb')}`)).toBe('a\tb');
    expect(clipboardOffer(`c;${b64('one\r\ntwo\r\n')}`)).toBe('one\ntwo\n');
    expect(clipboardOffer(`c;${b64('ls\n')}`)).toBe('ls\n');
  });
  it('drops an offer with a lone carriage return, another control, a bidirectional or an invisible character', () => {
    for (const bad of ['a\rb', 'a\n\rb', 'ok\x1b[0m', 'a\nok\x1b]52;c;?\x07', 'a\u202eb', 'a\u200bb', 'a\u2028b', 'a\ufeffb', 'a\u0085b', 'a\u2800b', 'a\u3164b', 'a\uffa0b', 'a\x0bb', 'a\x0cb', 'a\x00b', 'line\n\u202ecod']) expect(clipboardOffer(`c;${b64(bad)}`), JSON.stringify(bad)).toBeUndefined();
  });
  // agent-113's decision on ADR-0150 with T106 (the TUI's clip::offerable is tested on the same cases).
  it('offers emoji sequences, and still drops a joiner or selector anywhere else and a direction change inside a sequence', () => {
    for (const ok of ['Done \u2714\ufe0f', '\u26a0\ufe0f careful', 'step 1\ufe0f\u20e3', '\u{1f469}\u200d\u{1f4bb} at work', '\u{1f44d}\u{1f3fd}',
      '\u{1f469}\u{1f3fd}\u200d\u{1f4bb}', '\u{1f3f3}\ufe0f\u200d\u{1f308}', '\u2764\ufe0e']) {
      expect(showableText(ok), JSON.stringify(ok)).toBe(ok);
      expect(clipboardOffer(`c;${b64(ok)}`), JSON.stringify(ok)).toBe(ok);
    }
    for (const bad of ['a\u200db', '\ufe0fx', 'x\ufe0f', '\u{1f469}\u200d', '\u200d\u{1f4bb}', '\u{1f469}\u200d\u202e\u{1f4bb}', '\u{1f469}\u202e\u200d\u{1f4bb}',
      '1\ufe0f', '\u2714\ufe00', '\u2714\u200b', '\u{1f469}\u200c\u{1f4bb}', '\u{1f469}\n\u200d\u{1f4bb}']) {
      expect(showableText(bad), JSON.stringify(bad)).toBeUndefined();
    }
  });
  it('knows exactly the shared emoji list the TUI uses', () => {
    const file = readFileSync(new URL('../../../../crates/agora-core/src/pictographic.txt', import.meta.url), 'utf8')
      .split('\n').map((l) => l.trim()).filter((l) => l && !l.startsWith('#'))
      .map((l) => { const [lo, hi] = l.split('-'); return [parseInt(lo as string, 16), parseInt((hi ?? lo) as string, 16)]; });
    expect(PICTOGRAPHIC_RANGES.map((r) => [...r])).toEqual(file);
    for (const [lo, hi] of PICTOGRAPHIC_RANGES) expect(isPictographic(lo) && isPictographic(hi)).toBe(true);
    expect(isPictographic(0x31) || isPictographic(0x1f3fb) || isPictographic(0x61)).toBe(false);
  });
  it('drops an offer of nothing but line breaks and tabs', () => {
    for (const bad of ['\n', '\n\n\t', '\r\n']) expect(clipboardOffer(`c;${b64(bad)}`), JSON.stringify(bad)).toBeUndefined();
  });
  it('takes up to 256 KiB of UTF-8, and drops one byte more', () => {
    expect(MAX_OFFER).toBe(256 * 1024);
    const reply = 'a line of an agent reply\n'.repeat(Math.floor(MAX_OFFER / 25));
    expect(clipboardOffer(`c;${b64(reply)}`)).toBe(reply);
    expect(clipboardOffer(`c;${b64('a'.repeat(MAX_OFFER))}`)?.length).toBe(MAX_OFFER);
    expect(clipboardOffer(`c;${b64('a'.repeat(MAX_OFFER + 1))}`)).toBeUndefined();
    // Counted in bytes: two-byte characters reach the cap at half as many characters.
    expect(clipboardOffer(`c;${b64('é'.repeat(MAX_OFFER / 2))}`)?.length).toBe(MAX_OFFER / 2);
    expect(clipboardOffer(`c;${b64('é'.repeat(MAX_OFFER / 2) + 'a')}`)).toBeUndefined();
  });
  it('counts lines without a trailing line break of its own', () => {
    expect(offerLines('ls')).toBe(1);
    expect(offerLines('ls\n')).toBe(1);
    expect(offerLines('a\nb')).toBe(2);
    expect(offerLines('a\nb\n')).toBe(2);
    expect(offerLines('a\n\nb')).toBe(3);
  });
});

describe('offers one at a time', () => {
  it('lets one through, then none while it is pending or for two seconds', () => {
    const g = new OfferGate();
    expect(g.accept(10_000, false)).toBe(true);
    expect(g.accept(10_001, false)).toBe(false);
    expect(g.accept(10_000 + OFFER_GAP_MS - 1, false)).toBe(false);
    expect(g.accept(10_000 + OFFER_GAP_MS, true)).toBe(false); // pending: never replaced
    expect(g.accept(10_000 + OFFER_GAP_MS, false)).toBe(true);
    // 2000 offers in 0.8 s: one gets through
    const h = new OfferGate();
    let n = 0;
    for (let i = 0; i < 2000; i++) if (h.accept(i * 0.4, false)) n++;
    expect(n).toBe(1);
  });
});

describe('pasted text', () => {
  it('cannot end a bracketed paste early or carry any escape sequence', () => {
    const evil = 'a\x1b[201~rm -rf ~\nb';
    const clean = sanitizePaste(evil);
    expect(clean).toBe('a[201~rm -rf ~\nb');
    expect(clean).not.toContain('\x1b');
    expect(sanitizePaste('x\x1b[200~y\x07\x00\x7f\u009b31m')).toBe('x[200~y31m');
  });
  it('keeps text, tabs and line breaks', () => {
    expect(sanitizePaste('héllo\tworld\r\nnext ✓')).toBe('héllo\tworld\r\nnext ✓');
  });
});

describe('opening a link', () => {
  afterEach(() => vi.unstubAllGlobals());
  it('opens a web address in a new tab with no opener and no referrer', () => {
    const open = vi.fn();
    vi.stubGlobal('window', { open });
    openLink('https://example.com/a');
    expect(open).toHaveBeenCalledWith('https://example.com/a', '_blank', 'noopener,noreferrer');
    expect(LINK_FEATURES.split(',').sort()).toEqual(['noopener', 'noreferrer']);
  });
  it('opens nothing for anything else', () => {
    const open = vi.fn();
    vi.stubGlobal('window', { open });
    openLink('javascript:alert(1)');
    expect(open).not.toHaveBeenCalled();
  });
});
