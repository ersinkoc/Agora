// @vitest-environment jsdom
// t-16326: a key pressed the moment a dialog appears. Found in WebKit: Space on a task's title, then Escape at once, left the task open: the
// board's dialog under it took the key and let it go, and the task's own did not listen yet.
import { act, useLayoutEffect } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { useEscapeFromFirstPaint } from './dialogStack';

let host: HTMLDivElement;
let root: Root;
beforeEach(() => { vi.stubGlobal('IS_REACT_ACT_ENVIRONMENT', true); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

const escape = (target: Element) => target.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
function Top({ close }: { close: () => void }) { useEscapeFromFirstPaint(close); return <div><button>Close</button><form><input /></form></div>; }

it('closes by an Escape in the moment it is drawn, before any effect after the paint, and the dialog below never sees it', () => {
  const close = vi.fn();
  const below = vi.fn();
  document.addEventListener('keydown', below, true);
  function Page() { useLayoutEffect(() => { escape(host.querySelector('button')!); }, []); return <Top close={close} />; }
  act(() => root.render(<Page />));
  document.removeEventListener('keydown', below, true);
  expect(close).toHaveBeenCalledTimes(1);
  expect(below).not.toHaveBeenCalled();
});

it('leaves a key in a form to the form, and every key to the dialog itself from its third frame on', async () => {
  const close = vi.fn();
  act(() => root.render(<Top close={close} />));
  escape(host.querySelector('input')!);
  await act(async () => { for (let i = 0; i < 3; i++) await new Promise((done) => requestAnimationFrame(done)); });
  escape(host.querySelector('button')!);
  expect(close).not.toHaveBeenCalled();
});
