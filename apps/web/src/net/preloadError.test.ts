// t-5385: `vite:preloadError` is taken quietly while the page leaves; any other time it throws as before.
import { describe, expect, it } from 'vitest';
import { installPreloadErrorHandler } from './preloadError';

function host() {
  const target = new EventTarget();
  installPreloadErrorHandler(target as unknown as Window);
  return (type: string) => {
    const e = new Event(type, { cancelable: true });
    target.dispatchEvent(e);
    return e;
  };
}

describe('installPreloadErrorHandler', () => {
  it('takes the error while the page is leaving', () => {
    for (const leave of ['pagehide', 'beforeunload']) {
      const fire = host();
      fire(leave);
      expect(fire('vite:preloadError').defaultPrevented).toBe(true);
    }
  });

  it('lets it throw any other time, and again once the page is back from the back-forward cache', () => {
    const fire = host();
    expect(fire('vite:preloadError').defaultPrevented).toBe(false);
    fire('pagehide');
    fire('pageshow');
    expect(fire('vite:preloadError').defaultPrevented).toBe(false);
  });
});
