// t-12496: a window with a saved light or dark that is not the system's drew the system's scheme for a frame or two at every load, as
// the main script sets the theme after the first paint. `themeFirst.js` runs before the styles and says the saved scheme only.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { safeAddress } from '../plugins/safe';
import { GROUND_KEY, MODE_KEY, createThemeStore, loadState } from './store';
import type { StyleTarget } from './tokens';

const source = readFileSync(new URL('./themeFirst.js', import.meta.url), 'utf8');
const kv = (all: Record<string, string>) => ({ getItem: (k: string) => all[k] ?? null, setItem: () => {}, removeItem: () => {} });
// The colour it gives the empty page, with a system that prefers light or dark.
const ground = (storage: unknown, prefersLight = false, search = '') => {
  const set: string[] = [];
  const window = { localStorage: storage, matchMedia: () => ({ matches: prefersLight }) };
  new Function('window', 'document', 'location', source)(window, { documentElement: { dataset: {}, style: { setProperty: (k: string, v: string) => set.push(`${k}: ${v}`) } } }, { search });
  return set;
};
// The file as the page runs it: a classic script with only these globals.
const run = (storage: unknown, search = '') => {
  const dataset: Record<string, string> = {};
  const window = { get localStorage() { if (storage instanceof Error) throw storage; return storage; } };
  new Function('window', 'document', 'location', source)(window, { documentElement: { dataset } }, { search });
  return dataset;
};

describe('the saved scheme before the first paint', () => {
  it.each(['dark', 'light'])('%s: the same data-theme as the theme store sets, from the same key', (mode) => {
    const root = { dataset: {}, style: { setProperty: () => {}, removeProperty: () => {} } } as unknown as StyleTarget;
    for (const prefersLight of [true, false]) {
      createThemeStore({ kv: kv({ [MODE_KEY]: mode }), root, prefersLight: () => prefersLight }).apply();
      expect(run(kv({ [MODE_KEY]: mode }))).toEqual({ theme: root.dataset.theme });
    }
  });

  it.each([undefined, '', 'system', 'Light', 'light ', '{"a":1}', 'dark"><script>'])('leaves the page to the system for %j, as the store does', (value) => {
    const stored = kv(value === undefined ? {} : { [MODE_KEY]: value });
    expect(loadState(stored).mode).toBe('system');
    expect(run(stored)).toEqual({});
  });

  it('does nothing and throws nothing with no storage, or one that refuses', () => {
    expect(run(undefined)).toEqual({});
    expect(run(null)).toEqual({});
    expect(run(new Error('SecurityError'))).toEqual({});
    expect(run({ getItem: () => { throw new Error('refused'); } })).toEqual({});
  });

  it('reads nothing in safe mode, where the window shows the built-in theme', () => {
    const search = new URL(safeAddress('https://hub.example/#/')).search;
    expect(search).not.toBe('');
    expect(run(kv({ [MODE_KEY]: 'light' }), search)).toEqual({});
  });

  it('gives the empty page the colour the store will draw, for each scheme, forced or the system\'s (t-18999)', () => {
    const all: Record<string, string> = {};
    const memory = { getItem: (k: string) => all[k] ?? null, setItem: (k: string, v: string) => { all[k] = v; }, removeItem: (k: string) => { delete all[k]; } };
    const drawn: Record<string, string> = {};
    const root = { dataset: {}, style: { setProperty: (k: string, v: string) => { drawn[k] = v; }, removeProperty: (k: string) => { delete drawn[k]; } } } as unknown as StyleTarget;
    let prefersLight = false;
    const store = createThemeStore({ kv: memory, root, prefersLight: () => prefersLight });
    store.apply();
    expect(all[GROUND_KEY], 'the default themes need nothing').toBeUndefined();
    const added = store.import(JSON.stringify({ 'agora-theme': 1, name: 'Plum', scheme: 'dark', tokens: { 'surface-0': '#3a0030' } }));
    expect(added.ok).toBe(true);
    expect(all[GROUND_KEY]).toBe('#3a0030,');
    const starter = store.themes().find((x) => x.id.startsWith('starter-') && x.looks?.light);
    if (!starter) throw new Error('no starter theme with a light side');
    for (const id of [starter.id, 'light']) {
      store.choose(id);
      for (const mode of ['system', 'dark', 'light'] as const) {
        for (prefersLight of [true, false]) {
          store.setMode(mode);
          expect(ground(memory, prefersLight), `${id} ${mode} ${prefersLight}`).toEqual(drawn['--surface-0'] ? [`--surface-0: ${drawn['--surface-0']}`] : []);
        }
      }
    }
    // Back to the defaults: nothing stays behind for the next start.
    store.choose('dark');
    store.choose('light');
    expect(all[GROUND_KEY]).toBeUndefined();
  });

  it.each(['', ',', 'red,red', '#12,#12', '#1234567,#1234567', 'url(x),url(x)', '#fff;color:red,#fff}', '{"dark":"#000"}'])('leaves the page plain for %j', (value) => {
    for (const light of [true, false]) expect(ground(kv({ [GROUND_KEY]: value }), light)).toEqual([]);
  });

  it('gives no colour in safe mode', () => {
    expect(ground(kv({ [GROUND_KEY]: '#3a0030,#3a0030' }), false, new URL(safeAddress('https://hub.example/#/')).search)).toEqual([]);
  });

  it('stays a small classic script', () => {
    expect(source.length).toBeLessThan(1536);
    expect(source).not.toMatch(/^\s*(import|export)\b/m);
  });
});
