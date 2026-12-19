import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { countLines, decodeTerminalFrame, replayTail, HISTORY_PENDING_MAX, historyPairing, inputBytes, snapshotAfterSize, SNAPSHOT_WAIT_MS, type TerminalEvent } from './frames';

const u16x2 = (a: number, b: number) => new Uint8Array(new Uint16Array([a, b]).buffer); // little-endian hosts
const i32 = (v: number) => new Uint8Array(new Int32Array([v]).buffer);

describe('terminal frames', () => {
  it('decodes data and snapshot as bytes', () => {
    expect(decodeTerminalFrame(0, new Uint8Array([104, 105]))).toEqual({ type: 'data', bytes: new Uint8Array([104, 105]) });
    expect(decodeTerminalFrame(1, new Uint8Array([27]))?.type).toBe('snapshot');
  });
  it('decodes resize as cols then rows, little-endian', () => {
    expect(decodeTerminalFrame(2, u16x2(120, 40))).toEqual({ type: 'resize', cols: 120, rows: 40 });
  });
  it('decodes exit codes including signals (negative)', () => {
    expect(decodeTerminalFrame(3, i32(0))).toEqual({ type: 'exit', code: 0 });
    expect(decodeTerminalFrame(3, i32(-9))).toEqual({ type: 'exit', code: -9 });
  });
  it('ignores unknown kinds and malformed payloads instead of throwing', () => {
    expect(decodeTerminalFrame(9, new Uint8Array())).toBeUndefined();
    expect(decodeTerminalFrame(2, new Uint8Array([1, 2, 3]))).toBeUndefined();
    expect(decodeTerminalFrame(3, new Uint8Array())).toBeUndefined();
  });
  it('reads a view onto a larger buffer correctly', () => {
    const big = new Uint8Array([0, 0, 0xff, 0xff, 0xff, 0xff, 0, 0]);
    expect(decodeTerminalFrame(3, big.subarray(2, 6))).toEqual({ type: 'exit', code: -1 });
  });
  it('encodes typed text as UTF-8', () => {
    expect(Array.from(inputBytes('é'))).toEqual([0xc3, 0xa9]);
  });
});

describe('a snapshot is painted after the size that follows it', () => {
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.useRealTimers(); });
  const snap: TerminalEvent = { type: 'snapshot', bytes: new Uint8Array([1]) };
  const size: TerminalEvent = { type: 'resize', cols: 158, rows: 39 };
  const data: TerminalEvent = { type: 'data', bytes: new Uint8Array([2]) };
  const run = (...events: TerminalEvent[]) => { const out: string[] = []; const g = snapshotAfterSize((e) => out.push(e.type)); events.forEach((e) => g.push(e)); return { out, g }; };
  it('takes the size first and paints the snapshot then', () => {
    expect(run(snap, size).out).toEqual(['resize', 'snapshot']);
  });
  it('keeps output behind the snapshot it follows', () => {
    expect(run(snap, size, data).out).toEqual(['resize', 'snapshot', 'data']);
    expect(run(snap, data).out).toEqual(['snapshot', 'data']);
  });
  it('paints a snapshot that no size follows after a short wait', () => {
    const { out } = run(snap);
    expect(out).toEqual([]);
    vi.advanceTimersByTime(SNAPSHOT_WAIT_MS);
    expect(out).toEqual(['snapshot']);
  });
  it('paints a snapshot before a later one and passes a size on its own through', () => {
    expect(run(snap, snap, size).out).toEqual(['snapshot', 'resize', 'snapshot']);
    expect(run(size, data).out).toEqual(['resize', 'data']);
  });
  it('drops what it holds when disposed', () => {
    const { out, g } = run(snap);
    g.dispose();
    vi.advanceTimersByTime(SNAPSHOT_WAIT_MS * 2);
    expect(out).toEqual([]);
  });
});

describe('history (kind 4) is paired with the snapshot it comes before (ADR-0100)', () => {
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.useRealTimers(); });
  const bytes = (s: string) => new TextEncoder().encode(s);
  const text = (b?: Uint8Array) => (b ? new TextDecoder().decode(b) : undefined);
  const shape = (out: (TerminalEvent | undefined)[]) => out.map((e) => (e === undefined ? 'held' : e.type === 'snapshot' ? `snapshot(${text(e.history) ?? '-'})` : e.type));
  it('decodes kind 4 as history bytes', () => {
    expect(decodeTerminalFrame(4, bytes('h'))).toEqual({ type: 'history', bytes: bytes('h') });
  });
  it('holds history until its snapshot, which carries it, and never waits for history', () => {
    const p = historyPairing();
    expect(shape([p.frame({ type: 'history', bytes: bytes('a') }), p.frame({ type: 'history', bytes: bytes('b') }), p.frame({ type: 'snapshot', bytes: bytes('s') }),
      p.frame({ type: 'snapshot', bytes: bytes('t') }), p.frame({ type: 'data', bytes: bytes('d') })])).toEqual(['held', 'held', 'snapshot(ab)', 'snapshot(-)', 'data']);
  });
  it('drops held history on reset (a subscription ended without its snapshot)', () => {
    const p = historyPairing();
    p.frame({ type: 'history', bytes: bytes('stale') });
    p.reset();
    expect(shape([p.frame({ type: 'snapshot', bytes: bytes('s') })])).toEqual(['snapshot(-)']);
  });
  it('never holds more than one replay', () => {
    const p = historyPairing();
    p.frame({ type: 'history', bytes: new Uint8Array(HISTORY_PENDING_MAX - 1) });
    p.frame({ type: 'history', bytes: bytes('xy') });
    p.frame({ type: 'history', bytes: bytes('z') });
    expect(shape([p.frame({ type: 'snapshot', bytes: bytes('s') })])).toEqual(['snapshot(-)']);
    p.frame({ type: 'history', bytes: bytes('ok') });
    expect(shape([p.frame({ type: 'snapshot', bytes: bytes('s') })])).toEqual(['snapshot(ok)']);
  });
  it('keeps an over-cap replay dropped across an unrelated frame until its snapshot', () => {
    const p = historyPairing();
    p.frame({ type: 'history', bytes: new Uint8Array(HISTORY_PENDING_MAX) });
    p.frame({ type: 'history', bytes: bytes('overflow') }); // past the cap: this replay is dropped
    // An unrelated frame drops the held fragments, but must not start accepting this replay again.
    expect(p.frame({ type: 'data', bytes: bytes('d') })?.type).toBe('data');
    p.frame({ type: 'history', bytes: bytes('late') });
    expect(shape([p.frame({ type: 'snapshot', bytes: bytes('s') })])).toEqual(['snapshot(-)']);
    // The snapshot ends the dropped replay; the next one is paired as usual.
    p.frame({ type: 'history', bytes: bytes('ok') });
    expect(shape([p.frame({ type: 'snapshot', bytes: bytes('t') })])).toEqual(['snapshot(ok)']);
  });
  it('says a replay it could not hold was dropped, and counts a replay\'s lines', () => {
    const p = historyPairing();
    p.frame({ type: 'history', bytes: new Uint8Array(HISTORY_PENDING_MAX) });
    p.frame({ type: 'history', bytes: bytes('overflow') }); // past the cap
    const cut = p.frame({ type: 'snapshot', bytes: bytes('s') });
    expect(cut).toMatchObject({ type: 'snapshot', dropped: true });
    expect(cut?.type === 'snapshot' && cut.history).toBeFalsy();
    expect(shape([p.frame({ type: 'snapshot', bytes: bytes('t') })])).toEqual(['snapshot(-)']);
    expect(countLines(bytes('a\nb\n'))).toBe(2);
    expect(countLines(bytes('a\nb'))).toBe(2);
    expect(countLines(new Uint8Array())).toBe(0);
  });
  it('paints a snapshot with its history after the size that follows it', () => {
    const out: TerminalEvent[] = [];
    const g = snapshotAfterSize((e) => out.push(e));
    g.push({ type: 'snapshot', bytes: bytes('s'), history: bytes('ab') });
    expect(out).toEqual([]);
    g.push({ type: 'resize', cols: 80, rows: 24 });
    g.push({ type: 'data', bytes: bytes('d') });
    expect(shape(out)).toEqual(['resize', 'snapshot(ab)', 'data']);
  });
});

describe('replayTail (t-8862 fix)', () => {
  it('gives the last lines that hold text, without escape sequences, carriage returns or trailing spaces', () => {
    const bytes = new TextEncoder().encode('one\r\n\x1b[31mtwo\x1b[0m  \r\n\x1b]0;title\x07three\n\n');
    expect(replayTail(bytes, 2)).toEqual(['two', 'three']);
    expect(replayTail(bytes, 5)).toEqual(['one', 'two', 'three']);
    expect(replayTail(new Uint8Array(), 3)).toEqual([]);
  });
});
