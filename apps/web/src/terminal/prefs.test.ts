// @vitest-environment jsdom
// Terminal choices (Settings › Terminal and Advanced) are kept in this browser, so every window of it has them. F519015 (t-14027): a
// window open since before another changed one of them neither undoes that change by writing another, nor goes on showing its own
// old copy. Each `open()` is one window: its own copy of the module over the one storage.
import { afterEach, describe, expect, it, vi } from 'vitest';

type Prefs = typeof import('./prefs');
const open = async (): Promise<Prefs> => { vi.resetModules(); return import('./prefs'); };
const KEY = 'agora.terminal.prefs';

afterEach(() => { vi.restoreAllMocks(); localStorage.clear(); });

describe('terminal choices in two windows of one browser', () => {
  it('keep a change made in one window when the other changes another choice', async () => {
    const one = await open();
    const two = await open();
    one.setTerminalPrefs({ lineHeight: 1.2 });
    two.setTerminalPrefs({ scrollback: 10000 });
    expect((await open()).terminalPrefs()).toMatchObject({ lineHeight: 1.2, scrollback: 10000 });
    expect(two.terminalPrefs()).toMatchObject({ lineHeight: 1.2, scrollback: 10000 });
  });

  it('follow another window\'s change at once, and a cleared storage', async () => {
    const here = await open();
    const told = vi.fn();
    window.addEventListener('agora-terminal-prefs', told);
    localStorage.setItem(KEY, JSON.stringify({ lineHeight: 1.1, scrollback: 2000, readable: true, copyOnSelect: false, gpu: false }));
    window.dispatchEvent(new StorageEvent('storage', { key: KEY }));
    expect(here.terminalPrefs()).toMatchObject({ lineHeight: 1.1, scrollback: 2000, readable: true });
    expect(told).toHaveBeenCalled();
    // Another key changes nothing here.
    told.mockClear();
    window.dispatchEvent(new StorageEvent('storage', { key: 'agora.other' }));
    expect(told).not.toHaveBeenCalled();
    localStorage.clear();
    window.dispatchEvent(new StorageEvent('storage', { key: null }));
    expect(here.terminalPrefs()).toEqual(here.DEFAULT_PREFS);
    window.removeEventListener('agora-terminal-prefs', told);
  });

  it('hold for this visit when storage refuses the write', async () => {
    const here = await open();
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new DOMException('full', 'QuotaExceededError'); });
    here.setTerminalPrefs({ lineHeight: 1.2 });
    here.setTerminalPrefs({ scrollback: 20000 });
    expect(here.terminalPrefs()).toMatchObject({ lineHeight: 1.2, scrollback: 20000 });
  });
});
