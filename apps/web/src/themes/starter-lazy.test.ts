// t-10969: the window's start reads no starter theme. Reading and checking all 24 took ~45 ms of a cached first load at CPU x4 (the
// palette's "Theme: X" rows and the closed theme chooser each asked for every theme). The palette needs only their names; a starter
// theme is read when it is the chosen one, or when the list of all themes is asked for.
import { beforeEach, describe, expect, it, vi } from 'vitest';

const reads = vi.hoisted(() => ({ n: 0 }));
vi.mock('./file', async (load) => {
  const real = await load<typeof import('./file')>();
  return { ...real, deserialise: (text: string) => { reads.n += 1; return real.deserialise(text); } };
});

const { STARTER_FILES } = await import('./starter');
// A store from fresh modules, so no starter is read yet whatever an earlier test read (starter.ts keeps what it read).
async function freshStore(kv: ReturnType<typeof memory>) {
  vi.resetModules();
  const { createThemeStore } = await import('./store');
  return createThemeStore({ kv });
}

function memory(init: Record<string, string> = {}) {
  const m = new Map(Object.entries(init));
  return { getItem: (k: string) => m.get(k) ?? null, setItem: (k: string, v: string) => { m.set(k, v); }, removeItem: (k: string) => { m.delete(k); } };
}

describe('the starter themes at start', () => {
  beforeEach(() => { reads.n = 0; });

  it('are not read for the default theme, nor for the palette names', async () => {
    const store = await freshStore(memory());
    expect(store.active().id).toBeTruthy();
    expect(store.names().filter((n) => n.id.startsWith('starter-'))).toHaveLength(STARTER_FILES.length);
    expect(reads.n).toBe(0);
  });

  it('a chosen one is read alone, and all are read when the list of themes is asked for', async () => {
    const store = await freshStore(memory({ 'agora.theme.choice.v1': JSON.stringify({ dark: 'starter-dracula', light: 'light' }) }));
    expect(store.state().choice.dark).toBe('starter-dracula');
    store.active();
    expect(reads.n).toBe(1);
    expect(store.themes().filter((x) => x.id.startsWith('starter-'))).toHaveLength(STARTER_FILES.length);
    expect(reads.n).toBe(STARTER_FILES.length);
  });

  it('a sync that names a starter reads that one alone', async () => {
    const store = await freshStore(memory());
    store.applySync({ themes: [], removed: [], choice: { dark: 'starter-gruvbox', light: 'light' }, choiceAt: 2 });
    expect(store.state().choice.dark).toBe('starter-gruvbox');
    expect(reads.n).toBe(1);
  });
});
