// @vitest-environment jsdom
// Theme import (docs/ux/themes.md "Import from another app"): one small fixture per app, written for these tests from a palette of our
// own (no third-party theme is copied), each held to a golden format-2 file and its notes; the result goes through the same theme
// check as a hand-written file, so the floor still holds; the size cap; and hostile input (random and mutated text, deep nesting,
// entity and alias bombs, prototype keys), which never throws, never hangs and never makes a file the theme check would not read.
import { readFileSync } from 'node:fs';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../../i18n';
import { MAX_FILE_BYTES, readTheme, serialise, writeTheme } from '../file';
import { ANSI_NAMES, FLOOR, SYNTAX_KEYS, TERMINAL_KEYS } from '../look';
import { importErrorText, importNoteText } from '../messages';
import { createThemeStore } from '../store';
import { COLOR_TOKENS, contrast } from '../tokens';
import {
  type Converted, type ImportError, type ImportNote, IMPORT_FORMATS, convertTheme, deriveTokens, detectFormat, fromAlacritty, fromGhostty,
  fromITerm2, fromVsCode, fromWindowsTerminal, hexOf, importName, mix, parseHex,
} from './convert';
import { readJsonc, readToml, readYaml } from './read';

const dir = 'src/themes/import/fixtures';

it('does not form a hidden tag when a tab is removed from an imported theme name', () => {
  expect(importName('My\tTheme', '', '')).toBe('MyTheme');
  // U+DB41 U+DC41 is the surrogate pair for hidden tag U+E0041.
  expect(importName('\uDB41\t\uDC41', '', '')).toBe('—');
});
const fixture = (f: string) => readFileSync(`${dir}/${f}`, 'utf8');
// Each fixture, the name the browser gives its file, and the app it is from.
const FIXTURES = [
  ['harbour.itermcolors', 'harbour.itermcolors', 'iterm2'],
  ['harbour.toml', 'harbour.toml', 'alacritty'],
  ['harbour.yml', 'alacritty.yml', 'alacritty'],
  ['harbour-light', 'Harbour Light', 'ghostty'],
  ['harbour-settings.json', 'settings.json', 'windows-terminal'],
  ['harbour-color-theme.json', 'harbour-color-theme.json', 'vscode'],
  // Files with separate light and dark colours, and settings whose default profile names its scheme.
  ['harbour-both.itermcolors', 'harbour-both.itermcolors', 'iterm2'],
  ['harbour-pair-settings.json', 'settings.json', 'windows-terminal'],
  ['harbour-named-settings.json', 'settings.json', 'windows-terminal'],
] as const;

beforeEach(() => setLanguage('en'));

describe('each app\'s colour file becomes a format-2 theme', () => {
  for (const [f, name, format] of FIXTURES) {
    it(`${format}: ${f} matches its golden file and is accepted by the theme check`, async () => {
      const r = convertTheme(fixture(f), name, 'Imported theme');
      expect(r.ok).toBe(true);
      if (!r.ok) return;
      expect(r.format).toBe(format);
      // `schemes` only where a file fills both, so the goldens of one scheme stay as they were.
      const golden = { format: r.format, scheme: r.scheme, ...(r.schemes.length > 1 ? { schemes: r.schemes } : {}), name: r.name, file: r.file, notes: r.notes };
      await expect(`${JSON.stringify(golden, null, 2)}\n`).toMatchFileSnapshot(`fixtures/${f}.golden.json`);
      const judged = readTheme(r.file);
      expect(judged.ok, JSON.stringify(judged)).toBe(true);
      // Only what format 2 knows, built from closed lists: the scheme's tokens, terminal and syntax colours, nothing of the file's own.
      expect(r.schemes[0]).toBe(r.scheme);
      expect(Object.keys(r.file).sort()).toEqual(['agora-theme', 'name', ...r.schemes].sort());
      for (const scheme of r.schemes) {
        const section = r.file[scheme] as Record<string, Record<string, string>>;
        for (const k of Object.keys(section)) expect(['tokens', 'terminal', 'syntax']).toContain(k);
        for (const k of Object.keys(section.tokens ?? {})) expect(COLOR_TOKENS as readonly string[]).toContain(k);
        for (const k of Object.keys(section.terminal ?? {})) expect(TERMINAL_KEYS as readonly string[]).toContain(k);
        for (const k of Object.keys(section.syntax ?? {})) expect(SYNTAX_KEYS as readonly string[]).toContain(k);
      }
      // A note about one scheme names a scheme the file fills.
      for (const n of r.notes) if (n.in) expect(r.schemes).toContain(n.in);
      // Round trip: the theme it becomes, exported and imported again, is the same theme.
      if (judged.ok) {
        const store = createThemeStore();
        const first = store.import(serialise(r.file));
        expect(first.ok).toBe(true);
        if (!first.ok) return;
        // As the editor's Export writes it.
        const exported = serialise(writeTheme(first.theme, first.theme.name));
        const again = createThemeStore().import(exported);
        expect(again.ok).toBe(true);
        if (again.ok) expect(serialise(writeTheme(again.theme, again.theme.name))).toBe(exported);
      }
      // Every note is a sentence in both languages.
      for (const lang of ['en', 'tr']) {
        setLanguage(lang);
        for (const n of r.notes) { const s = importNoteText(n); expect(s, JSON.stringify(n)).not.toMatch(/theme-import|\{\s*\$/); }
      }
    });
  }

  it('fills the scheme of its background only, and says so', () => {
    const dark = convertTheme(fixture('harbour.toml'), 'harbour.toml') as Extract<Converted, { ok: true }>;
    const light = convertTheme(fixture('harbour-light'), 'Harbour Light') as Extract<Converted, { ok: true }>;
    expect([dark.scheme, light.scheme]).toEqual(['dark', 'light']);
    expect(dark.file.light).toBeUndefined();
    expect(light.file.dark).toBeUndefined();
    expect(dark.notes).toContainEqual({ code: 'scheme', scheme: 'dark' });
    expect(light.notes).toContainEqual({ code: 'scheme', scheme: 'light' });
    // The store adds it as the theme of that scheme only.
    const store = createThemeStore();
    const saved = store.import(serialise(light.file));
    expect(saved.ok).toBe(true);
    expect(store.state().choice).toEqual({ dark: 'dark', light: saved.ok ? saved.theme.id : '' });
  });

  it('reads iTerm2\'s float components, Display P3 and alpha', () => {
    const plist = (entries: string) => `<?xml version="1.0"?><plist version="1.0"><dict>${entries}</dict></plist>`;
    const colour = (key: string, r: number, g: number, b: number, extra = '') =>
      `<key>${key}</key><dict><key>Red Component</key><real>${r}</real><key>Green Component</key><real>${g}</real><key>Blue Component</key><real>${b}</real>${extra}</dict>`;
    const r = fromITerm2(plist(
      colour('Background Color', 0, 0, 0) + colour('Foreground Color', 1, 1, 1)
      + colour('Ansi 1 Color', 1, 0, 0, '<key>Color Space</key><string>P3</string>')
      + colour('Ansi 2 Color', 0, 1, 0, '<key>Alpha Component</key><real>0.5</real>')
      + colour('Ansi 3 Color', 2, -1, Number.NaN),
    ), 'x.itermcolors');
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    const term = (r.file.dark as { terminal: Record<string, string> }).terminal;
    expect(term.background).toBe('#000000');
    expect(term.red).toBe('#ff0000'); // P3's red is outside sRGB: clamped to sRGB's
    expect(term.green).toBe('#008000'); // half of green over black
    expect(term.yellow).toBeUndefined(); // NaN is not a number: the colour could not be read
    expect(r.notes).toContainEqual({ code: 'unreadable', keys: ['Ansi 3 Color'], more: 0 });
    expect(r.notes).toContainEqual({ code: 'colour-space', space: 'p3' });
    expect(r.notes).toContainEqual({ code: 'alpha', keys: ['green'], more: 0 });
    // A P3 colour inside sRGB lands on its sRGB value.
    const mid = fromITerm2(plist(colour('Background Color', 0.4, 0.4, 0.4, '<key>Color Space</key><string>P3</string>')), 'x') as Extract<Converted, { ok: true }>;
    expect((mid.file.dark as { terminal: Record<string, string> }).terminal.background).toBe('#666666');
    // A file with both sets and no plain keys fills both schemes.
    const variants = fromITerm2(plist(colour('Background Color (Dark)', 0, 0, 0) + colour('Background Color (Light)', 1, 1, 1)), 'x') as Extract<Converted, { ok: true }>;
    expect(variants.schemes).toEqual(['dark', 'light']);
    expect((variants.file.dark as { terminal: Record<string, string> }).terminal.background).toBe('#000000');
    expect((variants.file.light as { terminal: Record<string, string> }).terminal.background).toBe('#ffffff');
    expect(variants.notes[0]).toEqual({ code: 'both' });
    expect(variants.notes).not.toContainEqual(expect.objectContaining({ code: 'scheme' }));
    // Both sets dark by their backgrounds: one scheme after all, the dark set's, as before.
    const sameScheme = fromITerm2(plist(colour('Background Color (Dark)', 0, 0, 0) + colour('Background Color (Light)', 0.1, 0.1, 0.1)), 'x') as Extract<Converted, { ok: true }>;
    expect(sameScheme.schemes).toEqual(['dark']);
    expect(sameScheme.notes).toContainEqual({ code: 'variant', used: 'dark' });
    expect(sameScheme.notes).toContainEqual({ code: 'ignored', keys: ['Background Color (Light)'], more: 0 });
    // Only one set: that set, and which it was.
    const lightOnly = fromITerm2(plist(colour('Background Color (Light)', 1, 1, 1)), 'x') as Extract<Converted, { ok: true }>;
    expect(lightOnly.schemes).toEqual(['light']);
    expect(lightOnly.notes).toContainEqual({ code: 'variant', used: 'light' });
    // Plain keys win over the sets, as iTerm2 shows them.
    const plain = fromITerm2(plist(colour('Background Color', 0, 0, 0) + colour('Background Color (Dark)', 0, 0, 0) + colour('Background Color (Light)', 1, 1, 1)), 'x') as Extract<Converted, { ok: true }>;
    expect(plain.schemes).toEqual(['dark']);
    expect(plain.notes).not.toContainEqual(expect.objectContaining({ code: 'variant' }));
  });

  it('reads the colour notations of each app and refuses the rest', () => {
    expect(parseHex('#abc')).toEqual({ r: 0xaa, g: 0xbb, b: 0xcc, a: 1 });
    expect(parseHex('#11223380')?.a).toBeCloseTo(0x80 / 255);
    expect(parseHex('0x112233')).toEqual({ r: 0x11, g: 0x22, b: 0x33, a: 1 });
    expect(parseHex('112233')).toBeUndefined();
    expect(parseHex('112233', true)).toEqual({ r: 0x11, g: 0x22, b: 0x33, a: 1 });
    for (const bad of ['red', 'rgb(1,2,3)', '#12345', '0x123', '#1234567', '', 12, null]) expect(parseHex(bad, true), String(bad)).toBeUndefined();
    expect(mix('#000000', '#ffffff', 0.5)).toBe('#808080');
    expect(hexOf({ r: 300, g: -5, b: 127.6 })).toBe('#ff0080');
  });

  it('takes a VS Code terminal colour from the editor when the theme has none, and code colours from its token colours', () => {
    const r = fromVsCode('{"colors":{"editor.background":"#1e1e1e","editor.foreground":"#d4d4d4","terminal.ansiRed":"#f44747"},"tokenColors":[{"scope":"comment.line","settings":{"foreground":"#6a9955"}}]}', 'v.json');
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    const dark = r.file.dark as { terminal: Record<string, string>; syntax: Record<string, string> };
    expect(dark.terminal).toMatchObject({ background: '#1e1e1e', foreground: '#d4d4d4', red: '#f44747' });
    expect(dark.syntax).toEqual({ comment: '#6a9955' }); // `comment.line` starts with `comment.`
    expect(r.notes).toContainEqual({ code: 'fallback', key: 'background', from: 'editor.background' });
    // `include` and a token colours path name other files: never read, named as left out.
    const inc = fromVsCode('{"include":"./base.json","tokenColors":"./tokens.tmTheme","colors":{"terminal.background":"#000000"}}', 'v.json') as Extract<Converted, { ok: true }>;
    expect(inc.notes).toContainEqual({ code: 'ignored', keys: ['tokenColors'], more: 0 });
    expect(inc.notes).toContainEqual({ code: 'include' });
    const many = fromVsCode(JSON.stringify({ colors: { 'terminal.background': '#000000', 'editor.background': '#111111', 'sideBar.background': '#222222', danger: '#ff0000' } }), 'v.json') as Extract<Converted, { ok: true }>;
    expect(many.notes).toContainEqual({ code: 'window-colours', count: 3 });
  });

  it('takes the scheme a Windows Terminal settings file\'s default profile names, or both of a light and dark pair', () => {
    const scheme = (name: string, bg: string) => `{"name":"${name}","background":"${bg}","foreground":"${bg === '#000000' ? '#ffffff' : '#000000'}"}`;
    const settings = (colorScheme: string) =>
      `{"profiles":{"defaults":{"colorScheme":${colorScheme}}},"schemes":[${scheme('First', '#101010')},${scheme('Night', '#000000')},${scheme('Day', '#ffffff')}]}`;
    const named = fromWindowsTerminal(settings('"Day"'), 'settings.json') as Extract<Converted, { ok: true }>;
    expect([named.name, named.schemes]).toEqual(['Day', ['light']]);
    expect(named.notes).toContainEqual({ code: 'default-scheme', count: 3 });
    const pair = fromWindowsTerminal(settings('{"dark":"Night","light":"Day"}'), 'settings.json') as Extract<Converted, { ok: true }>;
    expect([pair.name, pair.schemes]).toEqual(['Night', ['dark', 'light']]);
    expect((pair.file.light as { terminal: Record<string, string> }).terminal.background).toBe('#ffffff');
    expect(pair.notes.slice(0, 2)).toEqual([{ code: 'both' }, { code: 'default-scheme', count: 3 }]);
    // Half a pair, a pair of one scheme, or a name the file does not hold (a built-in of the app's).
    const half = fromWindowsTerminal(settings('{"light":"Day","dark":"Campbell"}'), 'settings.json') as Extract<Converted, { ok: true }>;
    expect([half.name, half.schemes]).toEqual(['Day', ['light']]);
    const same = fromWindowsTerminal(settings('{"dark":"Night","light":"First"}'), 'settings.json') as Extract<Converted, { ok: true }>;
    expect([same.name, same.schemes]).toEqual(['Night', ['dark']]);
    for (const missing of ['"Campbell"', '{"dark":"Campbell","light":"One Half Light"}', '42', 'null']) {
      const r = fromWindowsTerminal(settings(missing), 'settings.json') as Extract<Converted, { ok: true }>;
      expect([r.name, r.schemes], missing).toEqual(['First', ['dark']]);
      expect(r.notes, missing).toContainEqual({ code: 'first-scheme', count: 3 });
    }
  });

  it('reads one Windows Terminal scheme, a list of them or a settings file with them', () => {
    const one = '{"name":"One","background":"#101010","foreground":"#eeeeee","purple":"#aa55ff","brightPurple":"#cc88ff"}';
    for (const text of [one, `[${one}]`, `{"schemes":[${one}]}`]) {
      const r = fromWindowsTerminal(text, 'x.json') as Extract<Converted, { ok: true }>;
      expect(r.name).toBe('One');
      expect((r.file.dark as { terminal: Record<string, string> }).terminal).toMatchObject({ magenta: '#aa55ff', 'bright-magenta': '#cc88ff' });
    }
  });

  it('reads Ghostty\'s palette lines, bare hex and cell colours', () => {
    const r = fromGhostty('background = 101010\nforeground = "#eeeeee"\ncursor-color = cell-foreground\npalette = 9 = #ff0000\npalette = 300=#000000\npalette = 3=goldenrod\n', 'g') as Extract<Converted, { ok: true }>;
    expect((r.file.dark as { terminal: Record<string, string> }).terminal).toMatchObject({ background: '#101010', foreground: '#eeeeee', cursor: '#eeeeee', 'bright-red': '#ff0000' });
    expect(r.notes).toContainEqual({ code: 'unreadable', keys: ['palette = 300=#000000', 'palette = 3'], more: 0 });
  });

  const ghosttyBase = 'background = #101010\nforeground = #eeeeee';
  const ghosttyCells = 'cursor-color = cell-foreground\nselection-background = cell-background';
  it.each([
    ['after the base colours', `${ghosttyBase}\n${ghosttyCells}`],
    ['before the base colours', `${ghosttyCells}\n${ghosttyBase}`],
    ['between repeated base colours', `background = #000000\nforeground = #ffffff\n${ghosttyCells}\n${ghosttyBase}`],
  ])('imports Ghostty cell colours declared %s', (_order, text) => {
    const result = convertTheme(text, 'Ghostty Example');
    expect(result).toMatchObject({ ok: true, format: 'ghostty', file: { dark: { terminal: {
      background: '#101010', foreground: '#eeeeee', cursor: '#eeeeee', selection: '#101010',
    } } } });
    if (result.ok) expect(result.notes).not.toContainEqual(expect.objectContaining({ code: 'unreadable' }));
  });

  it('tells the apps apart by extension, else by content', () => {
    expect(detectFormat('', 'a.itermcolors')).toBe('iterm2');
    expect(detectFormat('', 'a.TOML')).toBe('alacritty');
    expect(detectFormat('', 'a.yaml')).toBe('alacritty-yaml');
    expect(detectFormat('', 'a.json')).toBe('json');
    expect(detectFormat('<?xml version="1.0"?>', 'x')).toBe('iterm2');
    expect(detectFormat('// c\n{"a":1}', 'x')).toBe('json');
    expect(detectFormat('[colors.primary]\nbackground = "#000000"', 'x')).toBe('alacritty');
    expect(detectFormat('colors.primary.background = "#000000"', 'x')).toBe('alacritty');
    expect(detectFormat('colors:\n  primary:\n', 'x')).toBe('alacritty-yaml');
    expect(detectFormat('# a theme\npalette = 0=#000000', 'x')).toBe('ghostty');
    expect(detectFormat('hello', 'x')).toBeUndefined();
    expect(convertTheme('hello', 'notes.txt')).toEqual({ ok: false, error: 'unknown-format' });
    expect(convertTheme('{"unrelated": true}', 'x.json')).toEqual({ ok: false, error: 'no-colours', format: 'windows-terminal' });
    expect(convertTheme('{ not json', 'x.json')).toEqual({ ok: false, error: 'unreadable' });
  });
});

describe('the floor and the theme check hold after import', () => {
  it('never copies a key of the file, so a floor name in a file is left out, not themed', () => {
    const floorNames = Object.keys(FLOOR);
    const colors = Object.fromEntries(floorNames.map((k) => [k, '#ff0000']));
    const vs = convertTheme(JSON.stringify({ name: 'x', colors: { ...colors, 'terminal.background': '#000000', 'terminal.foreground': '#ffffff' } }), 'x.json') as Extract<Converted, { ok: true }>;
    const wt = convertTheme(JSON.stringify({ name: 'x', background: '#000000', foreground: '#ffffff', ...colors }), 'x.json') as Extract<Converted, { ok: true }>;
    const toml = convertTheme(`[colors.primary]\nbackground = "#000000"\nforeground = "#ffffff"\n[colors.danger]\nfocus = "#ff0000"\n`, 'x.toml') as Extract<Converted, { ok: true }>;
    for (const r of [vs, wt, toml]) {
      const text = JSON.stringify(r.file);
      for (const k of floorNames) expect(text, k).not.toContain(`"${k}"`);
      expect(readTheme(r.file).ok).toBe(true);
      expect(r.notes.some((n) => n.code === 'ignored' || n.code === 'window-colours')).toBe(true);
    }
  });

  it('goes through the same door as a theme file: a converted file with a floor key or an unsafe value is refused', () => {
    const r = convertTheme(fixture('harbour.toml'), 'harbour.toml') as Extract<Converted, { ok: true }>;
    const dark = r.file.dark as { tokens: Record<string, string> };
    const store = createThemeStore();
    expect(store.import(serialise({ ...r.file, dark: { ...dark, tokens: { ...dark.tokens, danger: '#00ff00' } } }))).toMatchObject({ ok: false, issues: [{ code: 'floor', item: 'danger' }] });
    expect(store.import(serialise({ ...r.file, name: 'a;b' }))).toMatchObject({ ok: false, issues: [{ code: 'unsafe', field: 'name' }] });
    expect(store.state().user).toHaveLength(0);
    expect(store.import(serialise(r.file)).ok).toBe(true);
  });

  it('cleans a name from the file: control and direction characters and the pieces a theme refuses are removed, and it is cut short', () => {
    expect(importName('Night\u202e\u0007 <script>; url(x) }', 'f.json', 'fallback')).toBe('Night script> x)');
    expect(importName('', 'C:\\themes\\Deep Sea.itermcolors', 'fallback')).toBe('Deep Sea');
    expect(importName(';;;', '<<<', 'Imported theme')).toBe('Imported theme');
    expect(importName('x'.repeat(200), '', '')).toHaveLength(60);
    expect(importName(42, '', '')).toBe('—');
    // Review of audit F2000: cleaning repeats until nothing is left to remove, so a long name is cut first (one removal per pass here).
    const nested = 'u'.repeat(65_000) + 'rl('.repeat(65_000);
    const t0 = performance.now();
    expect(importName(nested, '', '')).toBe('u'.repeat(60));
    expect(performance.now() - t0).toBeLessThan(1000);
    const r = convertTheme(JSON.stringify({ name: '<img src=x onerror=alert(1)>;', background: '#000000', foreground: '#ffffff' }), 'x.json') as Extract<Converted, { ok: true }>;
    expect(readTheme(r.file).ok).toBe(true);
    expect(r.name).not.toMatch(/[<;]/);
  });

  it('a palette whose text is hard to read on its background is refused by the theme check, as a hand-written one is', () => {
    const r = convertTheme('background = 202020\nforeground = 303030\n', 'low') as Extract<Converted, { ok: true }>;
    expect(r.notes).toContainEqual({ code: 'derived-kept' });
    const judged = readTheme(r.file);
    expect(judged.ok).toBe(false);
    if (!judged.ok) expect(judged.issues.map((i) => i.code)).toContain('terminal-contrast');
  });

  it('makes window colours that pass the theme check from any palette whose text reads on its background (property)', () => {
    let seed = 7;
    const rnd = () => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed / 2147483648; };
    const colour = () => hexOf({ r: rnd() * 255, g: rnd() * 255, b: rnd() * 255 });
    let tried = 0;
    // Random backgrounds, mid-greys among them (the hardest: both black and white text only just read there).
    const backgrounds = () => (tried % 5 === 0 ? hexOf({ r: 110 + rnd() * 20, g: 110 + rnd() * 20, b: 110 + rnd() * 20 }) : colour());
    while (tried < 400) {
      const bg = backgrounds();
      const fg = colour();
      if (contrast(fg, bg) < 4.5) continue;
      tried++;
      const palette = Object.fromEntries(ANSI_NAMES.map((n) => [n, colour()]));
      const tokens = deriveTokens({ ...palette, background: bg, foreground: fg } as Parameters<typeof deriveTokens>[0]);
      expect(tokens, `${bg} ${fg}`).toBeDefined();
      const text = JSON.stringify({ name: 'p', ...Object.fromEntries(ANSI_NAMES.map((n) => [n.replace(/^bright-(.)/, (_, c: string) => `bright${c.toUpperCase()}`).replace('magenta', 'purple').replace('Magenta', 'Purple'), palette[n]])), background: bg, foreground: fg });
      const r = convertTheme(text, 'p.json');
      expect(r.ok).toBe(true);
      if (!r.ok) continue;
      expect(r.notes, `${bg} ${fg}`).toContainEqual({ code: 'derived' });
      const judged = readTheme(r.file);
      expect(judged.ok, `${bg} ${fg} ${JSON.stringify(judged.ok ? '' : judged.issues)}`).toBe(true);
    }
  });
});

describe('bounded and hostile input', () => {
  it('refuses a file over the theme file cap before reading it', () => {
    const big = `{"name":"x","background":"#000000","foreground":"#ffffff","pad":"${'x'.repeat(MAX_FILE_BYTES)}"}`;
    expect(convertTheme(big, 'x.json')).toEqual({ ok: false, error: 'too-large' });
    // Counted in bytes, as the cap of a theme file is: 100 000 two-byte letters are over 256 KiB.
    expect(convertTheme(`# ${'ğ'.repeat(140_000)}`, 'g')).toEqual({ ok: false, error: 'too-large' });
  });

  it('refuses an XML entity or an internal DTD before parsing, and never loads an external one', () => {
    const bomb = '<?xml version="1.0"?><!DOCTYPE plist [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;">]><plist><dict><key>&b;</key><real>1</real></dict></plist>';
    expect(convertTheme(bomb, 'x.itermcolors')).toEqual({ ok: false, error: 'entities', format: 'iterm2' });
    expect(convertTheme('<?xml version="1.0"?><!DOCTYPE plist SYSTEM "file:///etc/passwd" [ ]><plist/>', 'x.itermcolors')).toMatchObject({ ok: false, error: 'entities' });
    expect(convertTheme('<plist><dict><key>Background Color</key><dict>', 'x.itermcolors')).toMatchObject({ ok: false, error: 'unreadable' });
  });

  it('keeps a key like __proto__ a plain key', () => {
    const toml = readToml('[__proto__]\npolluted = "yes"\n[constructor.prototype]\npolluted = "yes"\n__proto__.x = "1"\n');
    expect(toml.values.get('__proto__.polluted')).toBe('yes');
    const yaml = readYaml('__proto__:\n  polluted: yes\nconstructor:\n  prototype:\n    polluted: yes\n');
    expect(yaml.values.get('__proto__.polluted')).toBe('yes');
    readJsonc('{"__proto__":{"polluted":"yes"},"colors":{"__proto__":{"polluted":"yes"}}}');
    convertTheme('{"__proto__":{"polluted":"yes"},"colors":{"__proto__":{"polluted":"yes"},"terminal.background":"#000000"}}', 'x.json');
    convertTheme('__proto__ = 1\nbackground = 000000\n', 'g');
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });

  // Hostile input is read in time that grows with its size, not faster. A wall-clock bound of 2 s per input flaked under other builds'
  // load (the fuzz below did at 5 s), so two checks replace it, neither of which load can break:
  // - A growth ratio, where it can be measured. Each input is made at n and 4n and timed in interleaved samples; a sample repeats the
  //   run for about 15 ms, n runs 4 times as often as 4n (so both read as many characters and warm up alike), and the smallest sample
  //   of each size is kept (load only ever adds time). Linear work takes about 4 times as long at 4n, quadratic about 16. An input
  //   whose n takes under 5 ms is not judged by it: at a millisecond the engine's own steps (JSON.parse of deep brackets is several
  //   times faster per character below about 120,000 of them) say more than the reader does.
  // - A backstop: no input may take 10 s. Every input is cut at MAX_FILE_BYTES (256 KiB), where quadratic work costs minutes, while the
  //   slowest case takes about 0.1 s alone and well under 1 s at a load average of 23 on 12 cores.
  const GROWTH_LIMIT = 9;
  // In a whole parallel run beside other builds, the iTerm2 reader's case (jsdom's DOMParser) once read 21.9 at 4n while linear alone:
  // there a ratio cannot tell loaded linear work from quadratic, so the strict limit runs where nothing else does,
  // `scripts/local-ci.sh web-timing` (AGORA_WEB_TIMING=1, as t-14102 did for the layout and Markdown limits), and a parallel run holds
  // only work far worse than that (32) and the 10 s backstop.
  const LOADED_GROWTH_LIMIT = 32;
  const growth = (run: (n: number) => void, n: number) => {
    const sample = (k: number, reps: number) => {
      const t0 = performance.now();
      for (let i = 0; i < reps; i++) run(k);
      return (performance.now() - t0) / reps;
    };
    run(n); run(4 * n); // warm up
    const reps = Math.max(1, Math.ceil(15 / Math.max(sample(4 * n, 1), 0.01)));
    let small = Infinity; let large = Infinity;
    for (let i = 0; i < 5; i++) { small = Math.min(small, sample(n, 4 * reps)); large = Math.min(large, sample(4 * n, reps)); }
    return { ratio: large / small, small, large };
  };
  it('tells linear from quadratic work, whatever the load (the check below)', () => {
    const linear = (n: number) => { let a = 0; for (let i = 0; i < n * 2000; i++) a = (a + i) | 0; return a; };
    const quadratic = (n: number) => { let a = 0; for (let i = 0; i < n; i++) for (let j = 0; j < n; j++) a = (a + j) | 0; return a; };
    expect(growth(linear, 2000).ratio).toBeLessThan(GROWTH_LIMIT);
    expect(growth(quadratic, 2000).ratio).toBeGreaterThan(GROWTH_LIMIT);
  }, 30_000); // 0.35 s alone, 4.2 s at a load average of 23: never vitest's 5 s
  it('reads deep nesting, alias bombs and long lines in time that grows with the input, without throwing', () => {
    // Each case at size n; the 4n size is the size this test used with its old 2000 ms bound.
    const cases: [string, (n: number) => string, number][] = [
      ['x.json', (n) => '['.repeat(n), 50_000],
      ['x.json', (n) => `${'{"a":'.repeat(n)}1${'}'.repeat(n)}`, 10_000],
      ['x.itermcolors', (n) => `<plist>${'<dict><key>a</key>'.repeat(n)}</plist>`, 2_500],
      ['x.itermcolors', (n) => `<plist><dict>${'<key>a</key><real>1</real>'.repeat(n)}</dict></plist>`, 2_250],
      ['x.toml', (n) => `[colors.primary]\n${'a.'.repeat(n)}b = "#000000"`, 25_000],
      ['x.toml', (n) => `x = [${'['.repeat(n)}`, 25_000],
      ['x.toml', (n) => `x = """${'\n'.repeat(n)}`, 12_500],
      ['x.yml', (n) => `a: &a\n  b: c\n${Array.from({ length: n }, (_, i) => `k${i}: *a`).join('\n')}`, 500],
      ['x.yml', (n) => `${'  '.repeat(n)}a: b`, 12_500],
      ['g', (n) => `palette = ${'9'.repeat(n)}=#000000`, 50_000],
      ['g', (n) => '#'.repeat(n), 50_000],
      ['x.json', (n) => `"${'\\'.repeat(n + 1)}`, 50_000],
      ['x.json', (n) => `{${',  '.repeat(n)}}`, 20_000],
      ['x', (n) => `<!DOCTYPE${'<!DOCTYPE'.repeat(n)}`, 6_250],
    ];
    for (const [name, make, n] of cases) {
      const label = `${name} ${JSON.stringify(make(1).slice(0, 30))}`;
      let r: Converted | undefined;
      const { ratio, small, large } = growth((k) => { r = convertTheme(make(k), name); }, n);
      const limit = process.env.AGORA_WEB_TIMING === '1' ? GROWTH_LIMIT : LOADED_GROWTH_LIMIT;
      if (small >= 5) expect(ratio, `${label}: ${small.toFixed(1)} ms at n, ${large.toFixed(1)} ms at 4n`).toBeLessThan(limit);
      expect(large, label).toBeLessThan(10_000);
      const made = r;
      if (made?.ok) expect(() => readTheme(made.file)).not.toThrow();
    }
  }, 120_000);

  // The fuzz is seeded, so a failure replays: it names its seed and case, and AGORA_FUZZ_SEED=N (or a range, AGORA_FUZZ_SEED=1-40)
  // runs those seeds instead of 42. Its own time limit, not vitest's 5 s: one seed takes under a second alone, but 4.8 s at a load
  // average of 23 on blackview's 12 cores, and a full web run under other builds' load once failed at 5.4 s (follow-ups, Flaky tests).
  // A range keeps about 30 MB a seed in this jsdom environment (its DOMParser, which the iTerm2 reader uses, holds what it parsed;
  // the converter itself stays flat in node), so a range of more than about 60 seeds needs a larger heap.
  const fuzzSeeds = (() => {
    const v = (process.env.AGORA_FUZZ_SEED ?? '').trim();
    const range = /^(\d+)-(\d+)$/.exec(v);
    if (range) return Array.from({ length: Number(range[2]) - Number(range[1]) + 1 }, (_, i) => Number(range[1]) + i);
    return /^\d+$/.test(v) ? [Number(v)] : [42];
  })();
  it('never throws on random or mutated input, and any file it makes is one the theme check reads (fuzz)', () => {
    for (const first of fuzzSeeds) fuzzOnce(first);
  }, 30_000 * fuzzSeeds.length);
  const fuzzOnce = (first: number) => {
    let seed = first;
    const rnd = () => { seed = (seed * 1103515245 + 12345) % 2147483648; return seed / 2147483648; };
    const pieces = ['#', '0x', '=', ':', '[', ']', '{', '}', '"', "'", '\n', '  ', ',', '<', '>', '/', '*', '&', 'palette', 'colors', '<key>', '<dict>', '</dict>', '\\', '\u202e', '\u0000', '__proto__', 'ff', '1e309', 'NaN'];
    const mutate = (s: string) => {
      let out = s;
      const n = 1 + Math.floor(rnd() * 8);
      for (let i = 0; i < n; i++) {
        const at = Math.floor(rnd() * (out.length + 1));
        const op = rnd();
        if (op < 0.35) out = out.slice(0, at) + (pieces[Math.floor(rnd() * pieces.length)] as string) + out.slice(at);
        else if (op < 0.7) out = out.slice(0, at) + out.slice(at + 1 + Math.floor(rnd() * 20));
        else out = out.slice(0, at) + String.fromCharCode(Math.floor(rnd() * 0x3000)) + out.slice(at);
      }
      return out;
    };
    const sources = FIXTURES.map(([f, name]) => [fixture(f), name] as const);
    let made = 0;
    for (let i = 0; i < 1500; i++) {
      const [text, name] = i % 10 === 0
        ? [Array.from({ length: Math.floor(rnd() * 400) }, () => pieces[Math.floor(rnd() * pieces.length)]).join(''), (['x.json', 'x.toml', 'x.yml', 'x.itermcolors', 'g'] as const)[i % 5] as string]
        : [mutate((sources[i % sources.length] as readonly [string, string])[0]), (sources[i % sources.length] as readonly [string, string])[1]];
      // What a failure prints: enough to replay it (the seed and the case) and to read it (the file name and the input's start).
      const where = `seed ${first}, case ${i}, ${name}: ${JSON.stringify(text.slice(0, 300))}`;
      // Plain checks that throw with `where`: cheaper than an expect() per case, and the message names the seed and the case.
      const fail = (what: string, e?: unknown): never => { throw new Error(`${what} (${where})${e === undefined ? '' : `: ${String(e)}`}`); };
      let r: Converted;
      try { r = convertTheme(text, name, 'Imported theme'); } catch (e) { return fail('convertTheme threw', e); }
      if (!r.ok) continue;
      made++;
      if (!IMPORT_FORMATS.includes(r.format)) fail(`unknown format ${r.format}`);
      try { readTheme(JSON.parse(serialise(r.file))); } catch (e) { fail('its file does not read back', e); }
      // What it makes is the shape of format 2: never a value the theme check calls unsafe or unknown.
      const judged = readTheme(r.file);
      if (!judged.ok) for (const issue of judged.issues) if (!['contrast', 'terminal-contrast', 'region-contrast', 'more'].includes(issue.code)) fail(`the theme check calls it ${JSON.stringify(issue)}`);
    }
    expect(made, `seed ${first}`).toBeGreaterThan(500);
  };
});

describe('words', () => {
  const notes: ImportNote[] = [
    { code: 'scheme', scheme: 'dark' }, { code: 'scheme', scheme: 'light' }, { code: 'derived' }, { code: 'derived-kept' },
    { code: 'missing', keys: ['cursor', 'bright-white'], more: 2 }, { code: 'ignored', keys: ['a'], more: 0 }, { code: 'unreadable', keys: ['b'], more: 0 },
    { code: 'alpha', keys: ['red'], more: 0 }, { code: 'background-alpha' }, { code: 'selection-alpha' }, { code: 'colour-space', space: 'p3' },
    { code: 'colour-space', space: 'other' }, { code: 'variant', used: 'light' }, { code: 'first-scheme', count: 3 },
    { code: 'default-scheme', count: 3 }, { code: 'both' },
    { code: 'fallback', key: 'background', from: 'editor.background' }, { code: 'syntax', count: 1 }, { code: 'syntax', count: 6 },
    { code: 'window-colours', count: 1 }, { code: 'window-colours', count: 130 }, { code: 'include' },
  ];
  const errors: ImportError[] = ['too-large', 'unknown-format', 'unreadable', 'entities', 'no-colours'];
  for (const lang of ['en', 'tr']) {
    it(`has every note, error and app name in ${lang}`, () => {
      setLanguage(lang);
      const all = [...notes.map(importNoteText), ...errors.map(importErrorText), ...IMPORT_FORMATS.map((f) => t(`theme-import-format-${f}`))];
      for (const s of all) expect(s).not.toMatch(/theme-import|\{\s*\$|undefined/);
      expect(importNoteText({ code: 'missing', keys: ['cursor', 'bright-white'], more: 2 })).toContain(t('theme-terminal-cursor'));
      expect(importErrorText('too-large')).toContain('256');
    });
  }
});
