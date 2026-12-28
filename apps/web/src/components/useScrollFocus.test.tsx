// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { useScrollFocus } from './useScrollFocus';

it('adds one stop only while content overflows, and watches replacements', async () => {
  let resize = () => {};
  const observe = vi.fn();
  const disconnect = vi.fn();
  vi.stubGlobal('ResizeObserver', class {
    constructor(callback: () => void) { resize = callback; }
    observe = observe;
    disconnect = disconnect;
  });
  const host = document.createElement('div');
  const root = createRoot(host);
  function Page({ id, enabled = true }: { id: string; enabled?: boolean }) {
    const focus = useScrollFocus<HTMLDivElement>(enabled);
    return <div {...focus}><section key={id} /></div>;
  }
  try {
    act(() => root.render(<Page id="a" />));
    const box = host.firstElementChild as HTMLElement;
    expect(box.hasAttribute('tabindex')).toBe(false);
    let height = 99;
    Object.defineProperties(box, { clientHeight: { value: 100 }, scrollHeight: { get: () => height } });
    act(() => { height = 140; resize(); });
    expect(box.tabIndex).toBe(0);
    await act(async () => root.render(<Page id="b" />));
    expect(observe).toHaveBeenLastCalledWith(box.firstElementChild);
    act(() => { height = 100; resize(); });
    expect(box.hasAttribute('tabindex')).toBe(false);
    act(() => { height = 110; resize(); });
    expect(box.tabIndex).toBe(0);
    disconnect.mockClear();
    act(() => root.render(<Page id="b" enabled={false} />));
    expect(disconnect).toHaveBeenCalled();
    expect(box.hasAttribute('tabindex')).toBe(false);
  } finally {
    act(() => root.unmount());
    vi.unstubAllGlobals();
  }
});
