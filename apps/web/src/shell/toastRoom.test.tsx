// @vitest-environment jsdom
// t-6494: the window's toasts keep clear of the shell's right column: the column's width is on the page while the shell draws it, at its
// measured width, and gone once it is not.
import { act, useRef } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { TOAST_END, useToastRoom } from './toastRoom';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

function Column({ on }: { on: boolean }) {
  const ref = useRef<HTMLDivElement>(null);
  useToastRoom(ref, on);
  return on ? <div ref={ref} data-column="" /> : null;
}
const room = () => document.documentElement.style.getPropertyValue(TOAST_END);

it('puts the column\'s width on the page while it is drawn, and takes it away after', () => {
  const rect = Element.prototype.getBoundingClientRect;
  Element.prototype.getBoundingClientRect = function () { return { ...rect.call(this), width: (this as Element).hasAttribute('data-column') ? 44.4 : 0 }; };
  try {
    act(() => root.render(<Column on />));
    expect(room()).toBe('44px');
    act(() => root.render(<Column on={false} />));
    expect(room()).toBe('');
    act(() => root.render(<Column on />));
    expect(room()).toBe('44px');
    act(() => root.unmount());
    expect(room()).toBe('');
    root = createRoot(host);
  } finally {
    Element.prototype.getBoundingClientRect = rect;
  }
});
