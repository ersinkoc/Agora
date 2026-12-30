// @vitest-environment jsdom
// t-17782: the code that reads a picture is loaded with the first one. A load that hangs on the network must not keep Send, or the
// update's Reload, waiting for good.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { READ_LIMIT_MS, useComposerImages } from './composerImages';

let arrive: (code: object) => void = () => {};
vi.mock('../net/attachImage', () => new Promise((done) => { arrive = done; }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let images: ReturnType<typeof useComposerImages>;
function Box() { images = useComposerImages('n1/agent-4'); return null; }
const picture = () => new File([new Uint8Array([0x47, 0x49, 0x46])], 'a.gif', { type: 'image/gif' });
beforeEach(() => { vi.useFakeTimers(); root = createRoot(document.createElement('div')); act(() => root.render(<Box />)); });
afterEach(() => { act(() => root.unmount()); vi.useRealTimers(); });

it('waits for nothing any more once the composer holds what it held before', () => {
  act(() => { void images.add([picture()]); });
  expect([images.reading, images.isReading()]).toEqual([true, true]);
  act(() => images.restore([]));
  expect([images.reading, images.isReading()]).toEqual([false, false]);
});

it('leaves the pictures out, all at once, when the code that reads them does not load in time, and keeps them out when it comes late', async () => {
  act(() => { void images.add([picture(), picture(), picture()]); });
  await act(() => vi.advanceTimersByTimeAsync(READ_LIMIT_MS - 1000));
  expect([images.reading, images.isReading(), images.note]).toEqual([true, true, undefined]);
  await act(() => vi.advanceTimersByTimeAsync(2000));
  expect([images.reading, images.isReading(), images.note, images.leftOut.length]).toEqual([false, false, 'other', 3]);
  await act(async () => { arrive({ prepareImage: async () => ({ bytes: new Uint8Array([1]), type: 'image/gif' }) }); await vi.advanceTimersByTimeAsync(1000); });
  expect([images.images.length, images.note]).toEqual([0, 'other']);
});
