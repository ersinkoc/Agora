// t-6183 (M7.3): when an offline machine's certificate end, held from an older snapshot, passes, the window takes one fresh snapshot before
// it says the machine needs to join again: renewed meanwhile, nothing is said; never more than once for that end.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { CONTROL_KIND, decodeFrame, encodeFrame, EVENT_KIND, STREAM_CONTROL, STREAM_EVENTS } from './frame';
import { connectLive, type Socket } from './live';
import { machines, type View } from './view';

class FakeSocket implements Socket {
  binaryType = '';
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  sent: Uint8Array[] = [];
  closed = false;
  send(d: Uint8Array) {
    this.sent.push(d);
    // A live hub answers every ping.
    const f = decodeFrame(d);
    if (f?.streamId === STREAM_CONTROL && f.kind === CONTROL_KIND.PING) setTimeout(() => { if (!this.closed) this.frame(STREAM_CONTROL, CONTROL_KIND.PONG, f.payload); }, 0);
  }
  close() { this.closed = true; this.onclose?.(); }
  frame(streamId: number, kind: number, payload: Uint8Array) {
    const b = encodeFrame({ streamId, kind, payload });
    this.onmessage?.({ data: b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength) });
  }
  /** Whether its subscription asked to resume from a position (none: a fresh snapshot). */
  resumed() {
    const f = this.sent.map((b) => decodeFrame(b)).find((x) => x?.streamId === STREAM_EVENTS && x.kind === EVENT_KIND.SUBSCRIBE);
    return f ? agora.v1.Subscribe.decode(f.payload).afterPos != null : undefined;
  }
}

const HOUR = 3_600_000;
const T0 = 1_797_000_000_000;
const END = T0 + 2 * HOUR;

function setup() {
  const sockets: FakeSocket[] = [];
  let view: View | undefined;
  const live = connectLive({
    url: 'ws://hub/', token: 't',
    socket: () => { const s = new FakeSocket(); sockets.push(s); return s; },
    backoffMs: () => 100,
    wake: () => () => {},
    onState: () => {}, onView: (v) => { view = v; },
  });
  const last = () => sockets.at(-1) as FakeSocket;
  // The newest socket opens, is sent a snapshot in which the machine is offline with this certificate end, and answers the ping.
  const snapshot = (end: number) => {
    last().onopen?.();
    last().frame(STREAM_EVENTS, EVENT_KIND.SNAPSHOT, agora.v1.Snapshot.encode({ pos: 7, nodes: [{ nodeId: 'm', hostname: 'm', online: false, lastEventMs: T0 - HOUR, certEndsAtMs: end }] }).finish());
    last().frame(STREAM_CONTROL, CONTROL_KIND.PONG, new Uint8Array());
  };
  const ended = () => (view ? machines(view)[0]?.certEndedMs : undefined);
  return { live, sockets, last, snapshot, ended };
}

describe('a certificate end that passes after the snapshot (t-6183)', () => {
  beforeEach(() => { vi.useFakeTimers(); vi.setSystemTime(T0); });
  afterEach(() => { vi.useRealTimers(); });

  it('one fresh snapshot, then the words; never a second one for that end', () => {
    const t = setup();
    t.snapshot(END);
    expect(t.ended()).toBeUndefined();
    vi.advanceTimersByTime(2 * HOUR - 1000);
    expect(t.sockets).toHaveLength(1);
    expect(t.last().closed).toBe(false);
    vi.advanceTimersByTime(2000); // the end passes
    expect(t.sockets[0]?.closed).toBe(true);
    vi.advanceTimersByTime(100);
    expect(t.sockets).toHaveLength(2);
    t.snapshot(END); // the hub still says that end: it did not renew
    expect(t.last().resumed()).toBe(false);
    expect(t.ended()).toBe(END);
    vi.advanceTimersByTime(24 * HOUR);
    expect(t.sockets).toHaveLength(2);
    expect(t.last().closed).toBe(false);
    t.live.close();
  });

  it('renewed meanwhile: the fresh snapshot carries the new end, and nothing is said', () => {
    const t = setup();
    t.snapshot(END);
    vi.advanceTimersByTime(2 * HOUR + 1000);
    vi.advanceTimersByTime(100);
    expect(t.sockets).toHaveLength(2);
    t.snapshot(END + 60 * 24 * HOUR);
    expect(t.ended()).toBeUndefined();
    vi.advanceTimersByTime(24 * HOUR);
    expect(t.sockets).toHaveLength(2);
    t.live.close();
  });

  it('an end already past in the snapshot is the hub\'s word after it: said at once, no new connection', () => {
    const t = setup();
    t.snapshot(T0 - 1000);
    expect(t.ended()).toBe(T0 - 1000);
    vi.advanceTimersByTime(24 * HOUR);
    expect(t.sockets).toHaveLength(1);
    t.live.close();
  });

  it('waits while a command waits for its answer', () => {
    const t = setup();
    t.snapshot(END);
    void t.live.command('m', { agentList: {} }).catch(() => {});
    vi.advanceTimersByTime(2 * HOUR + 1000);
    expect(t.sockets[0]?.closed).toBe(false);
    // The answer comes; the next check reconnects.
    const req = t.last().sent.map((b) => decodeFrame(b)).find((f) => f?.streamId === 1);
    const id = req ? agora.v1.CommandRequest.decode(req.payload).requestId : '';
    t.last().frame(1, 1, agora.v1.CommandResponse.encode({ requestId: id, ok: {} }).finish());
    vi.advanceTimersByTime(5000);
    expect(t.sockets[0]?.closed).toBe(true);
    t.live.close();
  });
});
