// t-5385: `vite:preloadError` is taken quietly while the page leaves.
// t-5444: while the page stays the window is marked as updated (once), so it can say "Agora was updated"; a stylesheet's error is taken
// then too, a script's is left to throw.
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { appUpdated, installPreloadErrorHandler } from './preloadError';

// Vite's preload helper's words for a stylesheet, and the browser's for a script that is gone.
const CSS = new Error('Unable to preload CSS for http://hub/assets/TerminalView-1.css');
const SCRIPT = new TypeError('Failed to fetch dynamically imported module: http://hub/assets/TerminalView-1.js');

function host() {
  const target = new EventTarget();
  installPreloadErrorHandler(target as unknown as Window);
  return (type: string, payload: unknown = CSS) => {
    const e = Object.assign(new Event(type, { cancelable: true }), { payload });
    target.dispatchEvent(e);
    return e;
  };
}

beforeEach(() => appUpdated.reset());

describe('installPreloadErrorHandler', () => {
  it('takes the error while the page is leaving, and says nothing then', () => {
    for (const leave of ['pagehide', 'beforeunload']) {
      const fire = host();
      fire(leave);
      expect(fire('vite:preloadError').defaultPrevented).toBe(true);
      expect(appUpdated.get()).toBe(false);
    }
  });

  it('takes it while the page stays, and marks the window as updated: no uncaught error, no reload', () => {
    const fire = host();
    expect(fire('vite:preloadError').defaultPrevented).toBe(true);
    expect(appUpdated.get()).toBe(true);
  });

  it('while the page stays, leaves a script\'s error to throw, so the import rejects instead of resolving to nothing, and still marks', () => {
    const fire = host();
    expect(fire('vite:preloadError', SCRIPT).defaultPrevented).toBe(false);
    expect(appUpdated.get()).toBe(true);
    expect(fire('vite:preloadError', null).defaultPrevented).toBe(false);
    // While the page leaves, every one is taken, as before (t-5385).
    fire('pagehide');
    expect(fire('vite:preloadError', SCRIPT).defaultPrevented).toBe(true);
  });

  it('marks it again once the page is back from the back-forward cache', () => {
    const fire = host();
    fire('pagehide');
    fire('vite:preloadError');
    expect(appUpdated.get()).toBe(false);
    fire('pageshow');
    fire('vite:preloadError');
    expect(appUpdated.get()).toBe(true);
  });

  it('tells its listeners once, however many parts are missing', () => {
    const heard = vi.fn();
    const stop = appUpdated.subscribe(heard);
    const fire = host();
    fire('vite:preloadError');
    fire('vite:preloadError');
    appUpdated.mark();
    expect(heard).toHaveBeenCalledTimes(1);
    stop();
  });
});
