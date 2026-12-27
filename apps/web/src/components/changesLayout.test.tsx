// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { ChangesView } from './ChangesView';

const { highlight } = vi.hoisted(() => ({ highlight: vi.fn((text: string) => text) }));
vi.mock('../highlight/hl', () => ({ highlight }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
(globalThis as { ResizeObserver?: unknown }).ResizeObserver = class { observe() {} unobserve() {} disconnect() {} };
HTMLElement.prototype.scrollIntoView = () => {};

describe('changing the diff layout', () => {
  beforeEach(() => {
    setLanguage('en');
    localStorage.clear();
    highlight.mockClear();
  });

  it('keeps the existing syntax colours when switching between layouts', async () => {
    const diff = 'diff --git a/tiny.ts b/tiny.ts\n--- a/tiny.ts\n+++ b/tiny.ts\n@@ -1 +1 @@\n-const old = 1;\n+const next = 2;\n';
    const load = () => Promise.resolve(diff);
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);
    try {
      await act(async () => { root.render(<ChangesView load={load} />); });
      await act(async () => {
        await vi.waitFor(() => expect(highlight).toHaveBeenCalledTimes(3));
      });
      const painted = highlight.mock.calls.length;
      for (const label of ['Side by side', 'Unified']) {
        const radio = [...host.querySelectorAll<HTMLButtonElement>('[role=radio]')].find(b => b.textContent === label);
        expect(radio, label).toBeDefined();
        await act(async () => { radio!.click(); await Promise.resolve(); });
        expect(highlight.mock.calls.length, `${label} keeps the colours already computed`).toBe(painted);
        expect(host.textContent).toContain('const next = 2;');
      }
    } finally {
      act(() => root.unmount());
      host.remove();
    }
  });
});
