// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('PluginsDialog load guard', () => {
  afterEach(() => {
    vi.resetModules();
    vi.restoreAllMocks();
    document.body.innerHTML = '';
  });

  it('ignores a second load click while pickPackage is in flight and re-enables afterwards', async () => {
    let resolvePick!: (v: undefined) => void;
    const pickPackage = vi.fn(() => new Promise<undefined>((r) => { resolvePick = r; }));
    vi.doMock('./devReload', () => ({
      canWatchFiles: () => true,
      pickPackage,
      devReload: { watch: vi.fn(), unwatch: vi.fn() },
      useDevReload: () => ({ watching: [], problems: {} }),
    }));
    vi.doMock('./usePlugins', () => ({
      usePlugins: () => ({ plugins: [], safe: false, replaced: [], catalog: undefined }),
    }));
    vi.doMock('./PluginPresentation', () => ({
      usePluginPresentation: () => ({ muted: new Set(), order: [] }),
    }));
    vi.doMock('./store', () => ({
      pluginStore: { check: vi.fn(), install: vi.fn(), regrant: vi.fn(), remove: vi.fn(), hide: vi.fn(), kept: () => [] },
    }));

    const { PluginsDialog } = await import('./PluginsDialog');
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    await act(async () => { root.render(<PluginsDialog onClose={() => {}} />); });

    const loadBtn = () => [...document.body.querySelectorAll('button')].find((b) => /load/i.test(b.textContent ?? ''));
    await act(async () => {
      loadBtn()?.click();
      loadBtn()?.click();
    });
    expect(pickPackage).toHaveBeenCalledTimes(1);
    expect(loadBtn()?.disabled).toBe(true);

    resolvePick(undefined);
    await vi.waitFor(async () => {
      await act(async () => { await Promise.resolve(); });
      expect(loadBtn()?.disabled).toBe(false);
    });

    act(() => root.unmount());
    host.remove();
  }, 30_000);
});
