// @vitest-environment jsdom
// The Popover is placed again when its panel grows (t-12050), on the next frame and never inside the ResizeObserver's own call: placing
// sets the panel's max-height, a change of the observed size, which within that call is WebKit's "ResizeObserver loop" page error.
import { act, useRef } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { Popover } from './Popover';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
let observed: (() => void) | undefined;
let frames: FrameRequestCallback[] = [];
beforeEach(() => {
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
  vi.stubGlobal('ResizeObserver', class { constructor(cb: () => void) { observed = cb; } observe() {} disconnect() {} });
  vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => { frames.push(f); return frames.length; });
  vi.stubGlobal('cancelAnimationFrame', () => {});
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); observed = undefined; frames = []; });

function Open() {
  const anchor = useRef<HTMLButtonElement>(null);
  return <><button ref={anchor}>open</button><Popover anchor={anchor} label="Output" onClose={() => {}} data-test-panel="">text</Popover></>;
}

it('places itself again on the frame after its panel grows, not within the observer\'s call', () => {
  act(() => root.render(<Open />));
  const panel = document.querySelector<HTMLElement>('[data-test-panel]');
  expect(panel).not.toBeNull();
  expect(observed).toBeDefined();
  panel!.style.maxHeight = '1px';
  act(() => observed!());
  expect(panel!.style.maxHeight).toBe('1px');
  expect(frames).toHaveLength(1);
  act(() => frames[0]!(0));
  expect(panel!.style.maxHeight).not.toBe('1px');
});
