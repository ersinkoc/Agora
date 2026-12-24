// @vitest-environment jsdom
import { expect, it, vi } from 'vitest';
import { readHistory } from './readHistory';
import type { TerminalEvent } from './frames';

const bytes = (text: string) => new TextEncoder().encode(text);
const session = () => ({ sendInput: vi.fn(), resize: vi.fn(), close: vi.fn() });

it('keeps rows scrolled by trailing bytes and never replies to a cursor query', async () => {
  const stream = session();
  const done = vi.fn();
  readHistory({ connect(receive, options) {
    expect(options?.historyLines).toBe(1200);
    receive({ type: 'snapshot', bytes: bytes('one\r\ntwo') });
    receive({ type: 'resize', cols: 16, rows: 2 });
    receive({ type: 'data', bytes: bytes('\r\nthree\x1b[6n') });
    receive({ type: 'exit', code: 0 });
    return stream;
  } }, 1200, done, 3000, true);
  await vi.waitFor(() => expect(done).toHaveBeenCalledWith(['one'], { rows: ['two', 'three'], alternate: false, exitCode: 0 }));
  expect(stream.sendInput).not.toHaveBeenCalled();
  expect(stream.resize).not.toHaveBeenCalled();
  expect(stream.close).toHaveBeenCalledOnce();
});

it('cancels a held snapshot on navigation, even if the exit arrives afterwards', async () => {
  const stream = session();
  const done = vi.fn();
  let deliver!: (event: TerminalEvent) => void;
  const cancel = readHistory({ connect(receive) { deliver = receive; return stream; } }, 100, done, 3000, true);
  deliver({ type: 'snapshot', bytes: bytes('old') });
  cancel();
  deliver({ type: 'exit', code: 0 });
  await Promise.resolve();
  expect(done).not.toHaveBeenCalled();
  expect(stream.close).toHaveBeenCalledOnce();
});

it('allows a slow phone to load the parser after the machine has already answered', async () => {
  const stream = session();
  const done = vi.fn();
  const parser = await import('./lastScreen');
  let release!: () => void;
  const held = new Promise<void>(resolve => { release = resolve; });
  vi.doMock('./lastScreen', async () => { await held; return parser; });
  vi.useFakeTimers();
  try {
    readHistory({ connect(receive) {
      receive({ type: 'snapshot', bytes: bytes('ready') });
      receive({ type: 'resize', cols: 80, rows: 24 });
      receive({ type: 'exit', code: 0 });
      return stream;
    } }, 100, done, 3000, true);
    await vi.advanceTimersByTimeAsync(4000);
    expect(done).not.toHaveBeenCalled();
    release();
    await vi.waitFor(() => expect(done).toHaveBeenCalledWith([], expect.objectContaining({ rows: ['ready'] })));
  } finally {
    release();
    vi.useRealTimers();
    vi.doUnmock('./lastScreen');
  }
});
