// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { bundleEntry, watchBundle } from './bundleUpdate';
import { appUpdated } from './preloadError';

const path = '/assets/index-Ab12_e-f.js';
const settle = async () => { await Promise.resolve(); await Promise.resolve(); };
const reconnect = (watch: ReturnType<typeof watchBundle>) => {
  watch.link(false);
  watch.link(true);
};

beforeEach(() => appUpdated.reset());

describe('checking this window’s bundle after reconnect', () => {
  it('finds only a same-origin production entry script', () => {
    document.body.innerHTML = '<script type="module" src="/src/main.tsx"></script><script type="module" src="https://elsewhere.invalid/assets/index-other.js"></script>';
    expect(bundleEntry(document)).toBeUndefined();
    document.body.insertAdjacentHTML('beforeend', `<script type="module" src="${path}"></script>`);
    expect(bundleEntry(document)).toBe(path);
    document.body.replaceChildren();
  });

  it('probes once per reconnect and flags a missing bundle', async () => {
    const fetcher = vi.fn<typeof fetch>().mockResolvedValueOnce(new Response(null)).mockResolvedValueOnce(new Response(null, { status: 404 }));
    const watch = watchBundle(path, fetcher);
    watch.link(true);
    watch.link(true);
    expect(fetcher).not.toHaveBeenCalled();
    reconnect(watch);
    watch.link(true);
    await settle();
    expect(fetcher).toHaveBeenCalledExactlyOnceWith(path, {
      method: 'HEAD', cache: 'no-store', credentials: 'omit', redirect: 'error', signal: expect.any(AbortSignal),
    });
    expect(appUpdated.get()).toBe(false);
    reconnect(watch);
    await settle();
    expect(appUpdated.get()).toBe(true);
  });

  it('ignores a network error, an unfinished probe from the old connection, and dev builds', async () => {
    let previous: ((response: Response) => void) | undefined;
    const fetcher = vi.fn<typeof fetch>().mockImplementationOnce(() => new Promise(resolve => { previous = resolve; }))
      .mockRejectedValueOnce(new TypeError('network'));
    const watch = watchBundle(path, fetcher);
    watch.link(true);
    reconnect(watch);
    reconnect(watch);
    previous?.(new Response(null, { status: 404 }));
    await settle();
    expect(fetcher.mock.calls[0]?.[1]?.signal?.aborted).toBe(true);
    expect(appUpdated.get()).toBe(false);
    const dev = watchBundle(undefined, fetcher);
    dev.link(true);
    reconnect(dev);
    expect(fetcher).toHaveBeenCalledTimes(2);
  });
});
