// t-12496: a window with a saved light or dark that is not the system's drew the system's scheme for a frame or two at every load, as
// the main script sets the theme after the first paint. `themeFirst.js` runs before the styles and says the saved scheme only.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { safeAddress } from '../plugins/safe';
import { MODE_KEY, createThemeStore, loadState } from './store';
import type { StyleTarget } from './tokens';

const source = readFileSync(new URL('./themeFirst.js', import.meta.url), 'utf8');
const kv = (all: Record<string, string>) => ({ getItem: (k: string) => all[k] ?? null, setItem: () => {}, removeItem: () => {} });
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

  it('stays a small classic script', () => {
    expect(source.length).toBeLessThan(1024);
    expect(source).not.toMatch(/^\s*(import|export)\b/m);
  });
});
