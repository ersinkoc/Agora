import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { connectLive, type Socket } from './live';
import { CONTROL_KIND, decodeFrame, encodeFrame, EVENT_KIND, STREAM_CONTROL, STREAM_EVENTS } from './frame';
import { BEHIND_AFTER_MS, LAG_PROBE_GAP_MS } from './behind';

class FakeSocket implements Socket {
  binaryType = '';
  onopen: (() => void) | null = null;
  onmessage: ((e: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  sent: Uint8Array[] = [];
  send(data: Uint8Array) { this.sent.push(data); }
  close() {}
}

function setup(measure: (() => boolean) | null = () => true) {
  const sockets: FakeSocket[] = [];
  const log: string[] = [];
  connectLive({
    url: 'ws://hub/', token: 't', wake: () => () => {},
    socket: () => { const s = new FakeSocket(); sockets.push(s); return s; },
    onState: (s) => log.push(s), onView: () => {},
    onBehind: (b) => log.push(b ? 'behind' : 'caught-up'),
    ...(measure ? { measureLag: measure } : {}),
  });
  const s = sockets[0]!;
  s.onopen!();
  const deliver = (streamId: number, kind: number, payload: Uint8Array) => s.onmessage!({ data: encodeFrame({ streamId, kind, payload }) });
  deliver(STREAM_EVENTS, EVENT_KIND.SNAPSHOT, agora.v1.Snapshot.encode({ pos: 1 }).finish());
  deliver(STREAM_CONTROL, CONTROL_KIND.PONG, new Uint8Array());
  // The light pings: those with a nonce.
  const lagPings = () => s.sent.map((b) => decodeFrame(b)!).filter((f) => f.streamId === STREAM_CONTROL && f.kind === CONTROL_KIND.PING && f.payload.length > 0);
  // The hub echoes a ping's payload in its pong.
  const answer = () => { const p = lagPings().at(-1)!; deliver(STREAM_CONTROL, CONTROL_KIND.PONG, p.payload); };
  // The last mark said (the log also holds each pong's 'live').
  const mark = () => log.filter((x) => x === 'behind' || x === 'caught-up').at(-1);
  return { s, log, lagPings, answer, mark };
}

describe('a window behind what the hub sends it (t-5406)', () => {
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => { vi.useRealTimers(); });

  it('pings with a nonce once live, one at a time, and a quick answer never marks it', () => {
    const t = setup();
    expect(t.lagPings()).toHaveLength(0);
    vi.advanceTimersByTime(LAG_PROBE_GAP_MS);
    expect(t.lagPings()).toHaveLength(1);
    vi.advanceTimersByTime(LAG_PROBE_GAP_MS);
    expect(t.lagPings()).toHaveLength(1); // still out: no second one
    t.answer();
    vi.advanceTimersByTime(LAG_PROBE_GAP_MS);
    expect(t.lagPings()).toHaveLength(2);
    expect(t.log).not.toContain('behind');
  });

  it('an answer that does not come within 3 s marks it, and a quick one later clears it', () => {
    const t = setup();
    vi.advanceTimersByTime(LAG_PROBE_GAP_MS + BEHIND_AFTER_MS);
    expect(t.mark()).toBe('behind');
    t.answer(); // a 3 s round trip: still behind
    expect(t.mark()).toBe('behind');
    vi.advanceTimersByTime(LAG_PROBE_GAP_MS);
    vi.advanceTimersByTime(100);
    t.answer(); // 0.1 s: caught up
    expect(t.mark()).toBe('caught-up');
  });

  it('losing the link clears the mark before it says offline, so it never shows with "Connecting"', () => {
    const t = setup();
    vi.advanceTimersByTime(LAG_PROBE_GAP_MS + BEHIND_AFTER_MS);
    expect(t.mark()).toBe('behind');
    t.s.onclose!();
    expect(t.log.slice(-2)).toEqual(['caught-up', 'offline']);
  });

  it('a ping out across a sleep marks nothing, and the next one measures again', () => {
    const t = setup();
    vi.advanceTimersByTime(LAG_PROBE_GAP_MS); // a ping out
    // The device sleeps for a minute: the clock jumps, then the held timers fire.
    vi.setSystemTime(Date.now() + 60_000);
    vi.advanceTimersByTime(BEHIND_AFTER_MS);
    expect(t.mark()).toBeUndefined();
    t.answer(); // its answer, a minute late, counts for nothing
    expect(t.mark()).toBeUndefined();
    vi.advanceTimersByTime(LAG_PROBE_GAP_MS + BEHIND_AFTER_MS); // the next ping, unanswered for 3 s: behind again, as measured
    expect(t.mark()).toBe('behind');
  });

  it('measures nothing while the page is hidden or on a phone, and nothing without the option', () => {
    let shown = false;
    const hidden = setup(() => shown);
    vi.advanceTimersByTime(10 * LAG_PROBE_GAP_MS);
    expect(hidden.lagPings()).toHaveLength(0);
    shown = true;
    vi.advanceTimersByTime(LAG_PROBE_GAP_MS);
    expect(hidden.lagPings()).toHaveLength(1);

    const off = setup(null);
    vi.advanceTimersByTime(10 * LAG_PROBE_GAP_MS);
    expect(off.lagPings()).toHaveLength(0);
    expect(off.log).not.toContain('behind');
  });
});
