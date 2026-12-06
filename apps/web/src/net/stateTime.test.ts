// The Office state-time supplement (docs/reviews/2026-12-06-office-state-time-schema-supplement.md): a window that opens or reloads
// reads how long each agent has been in its state (`AgentSnapshot.state_since_ms` 62) and when each request was asked
// (`ApprovalSnapshot.requested_at_ms` 10) from the hub's snapshot, never later than its own clock; 0 is unknown, as before.
import { describe, expect, it } from 'vitest';
import { applyEvent, approvalList, emptyView, fromSnapshot, tiles } from './view';

const since = (v: ReturnType<typeof emptyView>, id = 'n/a') => tiles(v).find((t) => t.id === id)?.since;

describe('how long an agent has been in its state', () => {
  it('is read from the snapshot, unknown at 0, and never later than now', () => {
    const now = Date.now();
    const v = fromSnapshot({ agents: [
      { agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, state: 2, stateSinceMs: now - 180_000 },
      { agentId: 'n/b', nodeId: 'n', kind: 'k', running: true, state: 3 },
      { agentId: 'n/c', nodeId: 'n', kind: 'k', running: true, state: 1, stateSinceMs: now + 3_600_000 },
    ] });
    expect(since(v)).toBe(now - 180_000);
    expect(since(v, 'n/b')).toBeUndefined();
    const ahead = since(v, 'n/c');
    expect(ahead !== undefined && ahead <= Date.now()).toBe(true);
  });

  it('an interrupted agent is dated by its interruption, as the live event dates it, and by the snapshot\'s time when it has none', () => {
    const v = fromSnapshot({ agents: [
      { agentId: 'n/a', nodeId: 'n', kind: 'k', running: false, state: 4, interrupted: true, interruptedAtMs: 5_000, stateSinceMs: 6_000 },
      { agentId: 'n/b', nodeId: 'n', kind: 'k', running: false, state: 4, interrupted: true, stateSinceMs: 6_000 },
    ] });
    expect(since(v)).toBe(5_000);
    expect(since(v, 'n/b')).toBe(6_000);
  });

  it('keeps the time when its machine says the same process again and reports its state back', () => {
    const v = emptyView();
    const start = (pos: number, at: number, id = 'a', sameProcess = false) =>
      applyEvent(v, pos, { producerId: 'n', atMs: at, body: 'agentStarted', agentStarted: { agentId: id, nodeId: 'n', kind: 'k', sameProcess } });
    const state = (pos: number, at: number, s: number, id = 'a') =>
      applyEvent(v, pos, { producerId: 'n', atMs: at, body: 'agentStateChanged', agentStateChanged: { agentId: id, state: s } });
    start(1, 1_000);
    state(2, 2_000, 2);
    start(3, 3_000, 'b');
    start(4, 5_000, 'a', true);
    start(5, 6_000, 'b', true);
    expect(since(v, 'n/b')).toBe(3_000);
    state(6, 7_000, 2);
    expect(since(v)).toBe(2_000);
    state(7, 8_000, 1);
    expect(since(v)).toBe(8_000);
    // Said again, then reported in another state: that is a change, at its own time.
    start(8, 9_000, 'a', true);
    state(9, 10_000, 2);
    expect(since(v)).toBe(10_000);
    // A new start (not the same process) starts again.
    start(10, 11_000, 'b');
    expect(since(v, 'n/b')).toBe(11_000);
  });

  it('moves only when the state does: a repeated state or a change of who reported it keeps the time', () => {
    const v = fromSnapshot({ agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, state: 2, stateSinceMs: 1_000 }] });
    const state = (pos: number, at: number, s: number, reported = false) =>
      applyEvent(v, pos, { producerId: 'n', atMs: at, body: 'agentStateChanged', agentStateChanged: { agentId: 'a', state: s, reported } });
    state(1, 2_000, 2);
    state(2, 3_000, 2, true);
    expect(since(v)).toBe(1_000);
    state(3, 4_000, 1);
    expect(since(v)).toBe(4_000);
    // A window that does not know the time yet takes the first report's.
    const w = fromSnapshot({ agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, state: 2 }] });
    applyEvent(w, 1, { producerId: 'n', atMs: 7_000, body: 'agentStateChanged', agentStateChanged: { agentId: 'a', state: 2 } });
    expect(since(w)).toBe(7_000);
  });

  it('an end said twice keeps the first end\'s time, as the hub does', () => {
    const v = fromSnapshot({ agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, state: 2, stateSinceMs: 1_000 }] });
    const exit = (pos: number, at: number) =>
      applyEvent(v, pos, { producerId: 'n', atMs: at, body: 'agentExited', agentExited: { agentId: 'a', exitCode: 0 } });
    exit(1, 2_000);
    expect(since(v)).toBe(2_000);
    exit(2, 3_000);
    expect(since(v)).toBe(2_000);
  });
});

describe('when a request was asked', () => {
  it('is read from the snapshot (never later than now) and from the request event, and unknown at 0', () => {
    const now = Date.now();
    const v = fromSnapshot({
      agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, state: 2 }],
      approvals: [
        { approvalId: 'n/r1', agentId: 'n/a', action: 'run', detail: 'x', expiresAtMs: now + 60_000, requestedAtMs: now - 120_000 },
        { approvalId: 'n/r2', agentId: 'n/a', action: 'run', detail: 'y', expiresAtMs: now + 61_000 },
        { approvalId: 'n/r3', agentId: 'n/a', action: 'run', detail: 'z', expiresAtMs: now + 62_000, requestedAtMs: now + 3_600_000 },
      ],
    });
    applyEvent(v, 1, { producerId: 'n', atMs: now - 5_000, body: 'approvalRequested',
      approvalRequested: { approvalId: 'r4', agentId: 'a', action: 'run', detail: 'w', expiresAtMs: now + 63_000 } });
    const asked = new Map(approvalList(v).map((a) => [a.id, a.requestedAtMs]));
    expect(asked.get('n/r1')).toBe(now - 120_000);
    expect(asked.get('n/r2')).toBeUndefined();
    const ahead = asked.get('n/r3');
    expect(ahead !== undefined && ahead <= Date.now()).toBe(true);
    expect(asked.get('n/r4')).toBe(now - 5_000);
  });
});
