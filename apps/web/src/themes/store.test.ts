import { describe, expect, it } from 'vitest';
import { CHOICE_KEY, MAX_USER_THEMES, MODE_KEY, USER_KEY, createThemeStore, loadState, removedOf } from './store';
import { BUILT_IN, baseTokens, chromeOf, looksOf, serialiseTheme, textOf, themeFile } from './tokens';
import classicText from './starter/classic.json?raw';

function memory(init: Record<string, string> = {}) {
  const m = new Map(Object.entries(init));
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => { m.set(k, v); }, removeItem: (k: string) => { m.delete(k); }, m };
}
const broken = { getItem: () => { throw new Error('denied'); }, setItem: () => { throw new Error('full'); }, removeItem: () => { throw new Error('denied'); } };
function page() {
  const vars = new Map<string, string>();
  return { vars, root: { style: { setProperty: (k: string, v: string) => { vars.set(k, v); }, removeProperty: (k: string) => vars.delete(k) }, dataset: {} as Record<string, string | undefined> } };
}
const sand = BUILT_IN.find((b) => b.id === 'sand')!;
const slate = BUILT_IN.find((b) => b.id === 'slate')!;

describe('removal marks read from storage', () => {
  const uid = (n: number) => n.toString(16).padStart(24, '0');
  const marks = (count: number, base: number) => Array.from({ length: count }, (_, i) => ({ uid: uid(i + 1), at: base + i }));

  it('keeps the newest mark even when it comes after the reader prefix', () => {
    // Control: the same newest mark inside the prefix has always survived.
    expect(removedOf([{ uid: uid(999), at: 1000 }, ...marks(400, 1)])[0]).toEqual({ uid: uid(999), at: 1000 });
    // This newer mark follows the 400-entry prefix, so it must still win.
    const list = [...marks(400, 1), { uid: uid(998), at: 1 }, { uid: uid(999), at: 1000 }];
    expect(removedOf(list)[0], 'newest mark after 400 entries').toEqual({ uid: uid(999), at: 1000 });
  });

  it('keeps the latest edit of one id even when it comes after the reader prefix', () => {
    const list = [...marks(400, 1), { uid: uid(1), at: 1000 }];
    expect(removedOf(list).filter((r) => r.uid === uid(1))).toEqual([{ uid: uid(1), at: 1000 }]);
  });
});

describe('the chosen theme', () => {
  it('follows the system with Light and Dark when nothing is stored, and when storage throws', () => {
    for (const kv of [memory(), broken]) {
      let light = false;
      const s = createThemeStore({ kv, prefersLight: () => light });
      expect(s.state().mode).toBe('system');
      expect(s.active().id).toBe('dark');
      light = true;
      expect(s.active().id).toBe('light');
      expect(() => { s.choose('sand'); s.setMode('dark'); s.reset(); }).not.toThrow();
    }
  });

  it('keeps a choice made without storage (safe mode) for the visit when another tab changes what is stored (F2002)', () => {
    const s = createThemeStore({});
    s.setMode('dark');
    s.choose('slate');
    expect(s.import(serialiseTheme(themeFile(sand, 'Mine'))).ok).toBe(true);
    const before = s.state();
    s.reload(); // the 'storage' listener of initTheme
    expect(s.state()).toEqual(before);
  });

  it('applies the theme to the page and tells the terminals', () => {
    const { vars, root } = page();
    let applied = 0;
    let light = false;
    const s = createThemeStore({ kv: memory(), root, prefersLight: () => light, onApply: () => { applied++; } });
    s.apply();
    // Dark and Light are the stylesheet's own: only the scheme is set, nothing inline.
    expect(root.dataset.theme).toBe('dark');
    expect(vars.size).toBe(0);
    light = true;
    const before = s.state();
    s.systemChanged();
    expect(s.state()).not.toBe(before); // views showing the theme's name draw again
    expect(root.dataset.theme).toBe('light');
    s.choose('sand');
    expect(vars.get('--surface-0')).toBe(sand.tokens['surface-0']);
    s.choose('light');
    expect(vars.size).toBe(0);
    s.choose('large-text');
    // Following the system (light): choosing a dark theme makes it the dark choice without forcing dark.
    expect(s.state().mode).toBe('system');
    expect(root.dataset.theme).toBe('light');
    s.setMode('dark');
    expect(vars.get('--text-scale')).toBe('1.25');
    expect(applied).toBe(6);
  });

  it('is remembered in this browser, per scheme, and a forced scheme moves to the theme chosen', () => {
    const kv = memory();
    const s = createThemeStore({ kv });
    s.setMode('light');
    s.choose('slate');
    expect(s.state().mode).toBe('dark');
    s.choose('sand');
    expect(s.state()).toMatchObject({ mode: 'light', choice: { dark: 'slate', light: 'sand' } });
    expect(kv.m.get(MODE_KEY)).toBe('light');
    expect(loadState(kv)).toEqual(s.state());
    s.reset();
    expect(kv.m.has(MODE_KEY) || kv.m.has(CHOICE_KEY)).toBe(false);
    expect(s.state()).toMatchObject({ mode: 'system', choice: { dark: 'dark', light: 'light' } });
  });

  it('reads the earlier rung\'s stored scheme, and falls back from anything it cannot use', () => {
    expect(loadState(memory({ [MODE_KEY]: 'light' })).mode).toBe('light');
    const s = loadState(memory({ [MODE_KEY]: 'sepia', [CHOICE_KEY]: JSON.stringify({ dark: 'sand', light: 'nope' }), [USER_KEY]: '{' }));
    expect(s).toEqual({ mode: 'system', choice: { dark: 'dark', light: 'light' }, user: [] });
    // A stored theme is checked like an imported one: an unreadable one is dropped, the rest kept.
    const bad = { id: 'user-2', file: themeFile({ scheme: 'dark', tokens: { ...baseTokens('dark'), text: '#111111' } }, 'Bad') };
    const good = { id: 'user-1', file: themeFile(slate, 'Good') };
    const kept = loadState(memory({ [USER_KEY]: JSON.stringify([good, bad, { id: 'x', file: good.file }, good]), [CHOICE_KEY]: JSON.stringify({ dark: 'user-2' }) }));
    expect(kept.user.map((u) => u.name)).toEqual(['Good']);
    expect(kept.choice.dark).toBe('dark');
  });
});

describe('the person\'s themes', () => {
  it('keeps copies and added themes readable at the six-digit local id boundary', () => {
    const stored = (id: string) => memory({ [USER_KEY]: JSON.stringify([{ id, file: themeFile(sand, 'Edge') }]) });
    for (const id of ['user-5', 'user-999999']) {
      const kv = stored(id);
      const copied = createThemeStore({ kv }).copy(sand, 'Copy');
      expect(copied.ok).toBe(true);
      if (!copied.ok) continue;
      expect(copied.theme.id).toMatch(/^user-\d{1,6}$/);
      expect(loadState(kv).user.map((t) => t.name)).toContain('Copy');
    }

    const kv = stored('user-999999');
    const data = { name: sand.name, scheme: sand.scheme, tokens: sand.tokens, looks: looksOf(sand), chrome: chromeOf(sand), text: textOf(sand) };
    const added = createThemeStore({ kv }).add([data]);
    expect(added.ok).toBe(true);
    expect(loadState(kv).user.some((t) => t.id !== 'user-999999' && /^user-\d{1,6}$/.test(t.id))).toBe(true);
  });

  it('copies a built-in theme, changes it live, and refuses a change that would be hard to read', () => {
    const kv = memory();
    const { vars, root } = page();
    const s = createThemeStore({ kv, root });
    s.setMode('light');
    const c = s.copy(sand, 'Sand (mine)');
    expect(c.ok).toBe(true);
    if (!c.ok) return;
    expect(s.active().id).toBe(c.theme.id);
    expect(s.update(c.theme.id, { tokens: { accent: '#8a3a10' } }).ok).toBe(true);
    expect(vars.get('--accent')).toBe('#8a3a10');
    const r = s.update(c.theme.id, { tokens: { text: '#e0e0e0' } });
    expect(r.ok).toBe(false);
    expect(!r.ok && 'issues' in r && r.issues.every((i) => i.code === 'contrast')).toBe(true);
    expect(vars.get('--text')).toBe(sand.tokens.text); // the window stayed readable
    expect(s.update(c.theme.id, { name: '  ' }).ok).toBe(false);
    expect(s.update('dark', { tokens: { accent: '#000000' } }).ok).toBe(false); // built-in themes cannot change
    // Another tab sees it after a reload of what is stored.
    const other = createThemeStore({ kv });
    expect(other.active()).toMatchObject({ name: 'Sand (mine)', tokens: { accent: '#8a3a10' } });
  });

  it('imports a file, refuses a bad one with its reasons, exports what imports back, and deletes', () => {
    const kv = memory();
    const s = createThemeStore({ kv, prefersLight: () => true });
    const text = serialiseTheme({ 'agora-theme': 1, name: 'Night', scheme: 'dark', tokens: { accent: '#ff9f43', 'on-accent': '#1a1000' } });
    const r = s.import(text);
    expect(r.ok).toBe(true);
    if (!r.ok) return;
    expect(s.state().choice.dark).toBe(r.theme.id);
    expect(s.active().id).toBe('light'); // following a light system: the import waits for dark
    expect(s.import('{"agora-theme":1,"name":"x","scheme":"dark","tokens":{"accent":"red"}}')).toEqual({ ok: false, issues: [{ code: 'bad-value', token: 'accent' }] });
    const again = s.import(serialiseTheme(themeFile(r.theme, r.theme.name)));
    expect(again.ok && again.theme.tokens).toEqual(r.theme.tokens);
    expect(new Set(s.state().user.map((u) => u.id)).size).toBe(2);
    s.remove(again.ok ? again.theme.id : '');
    s.remove(r.theme.id);
    expect(s.state().user).toEqual([]);
    expect(s.state().choice.dark).toBe('dark');
    expect(loadState(kv).user).toEqual([]);
  });

  it('keeps a theme whose text is hard to read only on a coloured background: it loads, changes and imports, with the warning', () => {
    // Idle reads 3:1 on the surfaces (enough before #1021) but not 4.5:1 as words on its own background.
    const file = { 'agora-theme': 1, name: 'Dim idle', scheme: 'dark', tokens: { 'state-idle': '#707078' } } as const;
    const kv = memory({ [USER_KEY]: JSON.stringify([{ id: 'user-1', file }]) });
    expect(loadState(kv).user.map((u) => u.name)).toEqual(['Dim idle']); // stored before: never dropped
    const s = createThemeStore({ kv });
    const u = s.update('user-1', { tokens: { accent: '#9aa0ff' } });
    expect(u.ok && u.warnings?.map((w) => w.code)).toEqual(['tint-contrast']);
    expect(loadState(kv).user[0]?.tokens.accent).toBe('#9aa0ff');
    const i = s.import(serialiseTheme(file));
    expect(i.ok && i.warnings?.map((w) => (w.code === 'tint-contrast' ? `${w.fg}/${w.tint}` : w.code))).toEqual(['state-idle/idle']);
    expect(s.update('user-1', { tokens: { 'state-idle': '#8b8b96' } })).not.toHaveProperty('warnings');
  });

  it('keeps a stored theme that only the later checks warn about: the red on its surfaces, a badge, a control (#1054)', () => {
    const files = [
      { name: 'Light raised', tokens: { 'surface-2': '#38383e', 'text-muted': '#c4c4cc', accent: '#b0b6ff' }, code: 'kit-contrast' },
      { name: 'Dim text', tokens: { text: '#9c9ca4' }, code: 'kit-contrast' },
      { name: 'Dim idle icon', tokens: { 'state-idle': '#66666e' }, code: 'control-contrast' },
    ];
    // Tuned on the colours before Nightfall (the Classic starter): a stored file names every colour, as writeTheme writes it.
    const classic = (JSON.parse(classicText) as { dark: { tokens: Record<string, string> } }).dark.tokens;
    const kv = memory({ [USER_KEY]: JSON.stringify(files.map((f, i) => ({ id: `user-${i}`, file: { 'agora-theme': 1, name: f.name, scheme: 'dark', tokens: { ...classic, ...f.tokens } } }))) });
    expect(loadState(kv).user.map((u) => u.name)).toEqual(files.map((f) => f.name)); // never dropped
    const s = createThemeStore({ kv });
    files.forEach((f, i) => {
      const u = s.update(`user-${i}`, { tokens: { ...f.tokens, 'radius-s': '9px' } });
      expect(u.ok && u.warnings?.map((w) => w.code), f.name).toContain(f.code);
    });
  });

  it(`keeps at most ${MAX_USER_THEMES}`, () => {
    const s = createThemeStore({ kv: memory() });
    for (let i = 0; i < MAX_USER_THEMES; i++) expect(s.copy(slate, `n${i}`).ok).toBe(true);
    expect(s.copy(slate, 'one more')).toEqual({ ok: false, full: true });
    expect(new Set(s.state().user.map((u) => u.id)).size).toBe(MAX_USER_THEMES);
  });

  it('reloads shape changes from another tab and resets shape back to theme defaults (t-16271)', () => {
    const kv = memory();
    const tabA = createThemeStore({ kv });
    const tabB = createThemeStore({ kv });
    tabA.setShape({ corners: 'sharp' });
    tabB.reload();
    expect(tabB.shape().corners).toBe('sharp');
    tabB.setShape({ room: 'compact' });
    expect(tabB.shape()).toMatchObject({ corners: 'sharp', room: 'compact' });
    const beforeReset = tabB.shape().at;
    tabB.reset();
    expect(tabB.shape()).toMatchObject({ corners: 'theme', room: 'theme' });
    expect(tabB.shape().at).toBeGreaterThan(beforeReset);
  });
});
