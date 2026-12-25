// @vitest-environment jsdom
import { act, useEffect } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { historyRows, readHistory } from '../terminal/readHistory';
import type { TerminalEvent } from '../terminal/frames';
import { TerminalSurface } from './TerminalSurface';
import { TerminalHistory } from './TerminalHistory';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const bytes = (s: string) => new TextEncoder().encode(s);
const session = () => ({ sendInput: vi.fn(), resize: vi.fn(), close: vi.fn() });

it('reads logical rows from kind 4 replay, excluding CSI, padding and hidden controls', () => {
  const replay = '\x1b[?1049l\x1b[r\x1b[?6l\x1b[4l\x1b[?7h\x1b[0m\x1b(B\x0f\x1b[2J\x1b[3J\x1b[H' +
    'Türkçe\x1b[31m🪴\x1b[0m\r\n\r\n<script>\u202e\r\n\x1b[24;1H\n\n\n';
  expect(historyRows(bytes(replay))).toEqual(['Türkçe🪴', '', '<script>\u202e']);
  expect(historyRows()).toEqual([]);
  expect(historyRows(new Uint8Array(524289))).toEqual([]);
});

it('cancels a slow source without using late history or sending any input', () => {
  const stream = session();
  const done = vi.fn();
  let deliver: (e: TerminalEvent) => void = () => {};
  const close = readHistory({ connect(fn) { deliver = fn; return stream; } }, 1000, done);
  close();
  deliver({ type: 'snapshot', bytes: bytes('live'), history: bytes('late') });
  expect(done).not.toHaveBeenCalled();
  expect(stream.close).toHaveBeenCalledOnce();
  expect(stream.sendInput).not.toHaveBeenCalled();
  expect(stream.resize).not.toHaveBeenCalled();
});

it('shows only retained text, searches beyond the newest page and closes immediately', () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  const stream = session();
  try {
    act(() => root.render(<TerminalHistory source={{ connect(fn, options) {
      expect(options?.historyLines).toBeGreaterThan(0);
      fn({ type: 'snapshot', bytes: bytes('live'), history: bytes('First\r\n' + 'last\r\n'.repeat(100)) });
      return stream;
    } }} />));
    expect(stream.close).toHaveBeenCalledOnce();
    expect(host.querySelector('pre')?.textContent).not.toContain('First');
    const input = host.querySelector('input')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'FIRST');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(host.querySelector('pre')?.textContent).toBe('First');
  } finally { act(() => root.unmount()); }
});

it('keeps the existing viewer size until a replacement relay is ready', async () => {
  const root = createRoot(document.createElement('div'));
  let open = 0;
  let gaps = 0;
  const source = { connect: (_receive?: (event: TerminalEvent) => void) => {
    open++;
    return { ...session(), close() { if (--open === 0) gaps++; } };
  } };
  function Live() {
    useEffect(() => source.connect().close, []);
    return null;
  }
  for (const reading of [false, true, false]) {
    await act(async () => root.render(<TerminalSurface reading={reading} source={source}>{reading ? null : <Live />}</TerminalSurface>));
    expect(open).toBe(1);
    expect(gaps).toBe(0);
  }
  await act(async () => root.unmount());
  expect(open).toBe(0);
});

it("an ended agent's history (t-13780): no way back to a Terminal, a short wait, and plain words when its machine no longer has it", () => {
  vi.useFakeTimers();
  const host = document.createElement('div');
  const root = createRoot(host);
  try {
    act(() => root.render(<TerminalHistory ended source={{ connect() { return session(); } }} />));
    // t-13964: its note waits until there are lines; meanwhile it is loading.
    expect(host.textContent).not.toContain('This agent has ended.');
    expect(host.textContent).toContain('Loading earlier messages');
    expect(host.textContent).not.toContain('Select Terminal');
    act(() => { vi.advanceTimersByTime(2900); });
    expect(host.textContent).not.toContain('no longer available');
    expect(host.querySelector('input[type=search]')).not.toBeNull();
    act(() => { vi.advanceTimersByTime(200); });
    expect(host.textContent).toContain("This agent's output is no longer available on its machine.");
    // t-13964: nothing is left to find; asking the machine again stays possible.
    expect(host.querySelector('input[type=search]')).toBeNull();
    expect(host.querySelector<HTMLButtonElement>('button[aria-label="Refresh terminal history"]')?.disabled).toBe(false);
    expect(host.textContent).not.toContain('Check the connection');
  } finally {
    act(() => root.unmount());
    vi.useRealTimers();
  }
});

it("an ended agent's history with its machine away says when it will be shown, and asks nothing (t-13780)", () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  const connect = vi.fn(() => session());
  try {
    act(() => root.render(<TerminalHistory ended away="laptop" source={{ connect }} />));
    expect(host.textContent?.replace(/[\u2068\u2069]/g, '')).toContain('Shown when laptop is back.');
    expect(connect).not.toHaveBeenCalled();
  } finally { act(() => root.unmount()); }
});

it("the machine's `agent.not_found` ends the wait at once; any other refusal keeps it (t-13780, agent-69's finding)", () => {
  vi.useFakeTimers();
  try {
    const done = vi.fn();
    let refuse: ((code: string) => void) | undefined;
    readHistory({ connect(_fn, options) { refuse = options?.onRefused; return session(); } }, 100, done, 10000);
    refuse?.('node.offline');
    expect(done).not.toHaveBeenCalled();
    refuse?.('agent.not_found');
    expect(done).toHaveBeenCalledWith('gone');
    refuse?.('agent.not_found');
    expect(done).toHaveBeenCalledOnce();
    const host = document.createElement('div');
    const root = createRoot(host);
    let refuseView: ((code: string) => void) | undefined;
    act(() => root.render(<TerminalHistory source={{ connect(_fn, options) { refuseView = options?.onRefused; return session(); } }} />));
    act(() => refuseView?.('agent.not_found'));
    expect(host.textContent).toContain("This agent's output is no longer available on its machine.");
    expect(host.textContent).not.toContain('Select Terminal');
    act(() => root.unmount());
  } finally { vi.useRealTimers(); }
});

it("an ended agent's note waits until there are lines (t-13964): not while its machine is away, nor before the rows came", () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  let deliver: (e: TerminalEvent) => void = () => {};
  try {
    act(() => root.render(<TerminalHistory ended away="laptop" source={{ connect: () => session() }} />));
    expect(host.textContent).not.toContain('Only the lines its machine still kept');
    act(() => root.render(<TerminalHistory ended source={{ connect(fn) { deliver = fn; return session(); } }} />));
    expect(host.textContent).not.toContain('Only the lines its machine still kept');
    act(() => deliver({ type: 'snapshot', bytes: bytes(''), history: bytes('$ make\r\nok\r\n') }));
    expect(host.textContent).toContain('Only the lines its machine still kept');
  } finally { act(() => root.unmount()); }
});

it('the find field is back when the lines come after all, and stays over a running agent whose history could not be read (t-13964)', () => {
  vi.useFakeTimers();
  const host = document.createElement('div');
  const root = createRoot(host);
  let deliver: (e: TerminalEvent) => void = () => {}, refuse: ((code: string) => void) | undefined;
  const source = { connect(fn: (e: TerminalEvent) => void, options?: { onRefused?: (code: string) => void }) { deliver = fn; refuse = options?.onRefused; return session(); } };
  const field = () => host.querySelector('input[type=search]');
  try {
    act(() => root.render(<TerminalHistory ended source={source} />));
    act(() => refuse?.('agent.not_found'));
    expect(field()).toBeNull();
    act(() => host.querySelector<HTMLButtonElement>('[data-terminal-history] button')?.click());
    act(() => deliver({ type: 'snapshot', bytes: bytes(''), history: bytes('$ make\r\nok\r\n') }));
    expect(host.textContent).toContain('$ make');
    expect(field()).not.toBeNull();
    act(() => root.render(<TerminalHistory key="running" source={{ connect: () => session() }} />));
    act(() => { vi.advanceTimersByTime(60_000); });
    expect(host.textContent).toContain('Check the connection');
    expect(field()).not.toBeNull();
  } finally {
    act(() => root.unmount());
    vi.useRealTimers();
  }
});

it('keeps the recorded columns, final output and exit, including after a refused refresh', async () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  const stream = session();
  const paid = vi.fn();
  let requests = 0;
  try {
    act(() => root.render(<TerminalHistory ended source={{ connect(fn, options) {
      if (++requests > 1) options?.onRefused?.(requests === 2 ? 'agent.not_found' : 'auth.forbidden');
      else {
        fn({ type: 'snapshot', history: bytes('earlier\r\n'), bytes: bytes('\x1b[2J\x1b[H12345678X') });
        fn({ type: 'resize', cols: 8, rows: 4 });
        fn({ type: 'data', bytes: bytes('\x1b[3;3Hend'), done: paid });
        fn({ type: 'exit', code: 3 });
      }
      return stream;
    } }} />));
    await act(async () => { await vi.waitFor(() => expect(stream.close).toHaveBeenCalledOnce()); });
    expect(host.querySelector('[data-last-screen]')?.textContent).toBe('12345678\nX\n  end');
    expect(host.textContent).toContain('earlier');
    expect(host.textContent).toContain('exit code 3');
    expect(host.textContent).toContain('up to a day');
    expect(stream.close).toHaveBeenCalledOnce();
    expect(paid).toHaveBeenCalledOnce();
    expect(stream.sendInput).not.toHaveBeenCalled();
    expect(stream.resize).not.toHaveBeenCalled();
    act(() => host.querySelector<HTMLButtonElement>('button[aria-label="Refresh terminal history"]')!.click());
    expect(requests).toBe(2);
    expect(host.textContent).toContain('end');
    expect(host.querySelector('[data-last-screen]')).not.toBeNull();
    const input = host.querySelector('input')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'END');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(host.querySelector('[data-last-screen]')?.textContent).toBe('  end');
    expect(host.textContent).not.toContain('earlier');
    act(() => host.querySelector<HTMLButtonElement>('button[aria-label="Refresh terminal history"]')!.click());
    expect(host.querySelector('[data-last-screen]')).toBeNull();
    expect(host.textContent).toContain('no longer available');
  } finally { act(() => root.unmount()); }
});

it('labels an alternate screen separately from the retained rows and omits the unknown exit code', async () => {
  const host = document.createElement('div');
  const root = createRoot(host);
  const stream = session();
  try {
    act(() => root.render(<TerminalHistory ended source={{ connect(fn) {
      fn({ type: 'snapshot', history: bytes('earlier\r\n'), bytes: bytes('\x1b[?1049h\x1b[H\x1b[32mTürkçe\x1b[0m') });
      fn({ type: 'resize', cols: 80, rows: 24 });
      fn({ type: 'exit', code: -2147483648 });
      return stream;
    } }} />));
    await act(async () => { await vi.waitFor(() => expect(stream.close).toHaveBeenCalledOnce()); });
    expect(host.textContent).toMatch(/earlier.*Last screen of a full-screen program.*Türkçe/s);
    expect(host.textContent).not.toContain('2147483648');
  } finally { act(() => root.unmount()); }
});
