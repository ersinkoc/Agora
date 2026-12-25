// ADR-0147 Amendment A (t-2314): the window reads an agent's unread Team chat count from the hub's snapshot (`AgentSnapshot` 57/58) and
// the machine's `AgentUnreadChanged`, keeps it only while the agent runs, and never shows a time later than its own clock.
import { describe, expect, it } from 'vitest';
import { applyEvent, emptyView, fromSnapshot, tiles, unreadOf } from './view';

const started = (v: ReturnType<typeof emptyView>, pos: number, agentId = 'a', producerId = 'n') =>
  applyEvent(v, pos, { producerId, body: 'agentStarted', agentStarted: { agentId, nodeId: producerId, kind: 'k' } });
const unread = (v: ReturnType<typeof emptyView>, pos: number, count: number, oldestAtMs: number, agentId = 'a', producerId = 'n') =>
  applyEvent(v, pos, { producerId, body: 'agentUnreadChanged', agentUnreadChanged: { agentId, count, oldestAtMs } });
const chip = (v: ReturnType<typeof emptyView>, id = 'n/a') => {
  const t = tiles(v).find((x) => x.id === id);
  return t ? [t.unreadMessages, t.unreadSinceMs] : undefined;
};

describe('an agent\'s unread count', () => {
  it('follows the machine\'s changes while the agent runs, and a 0 hides it', () => {
    const v = emptyView();
    started(v, 1);
    expect(chip(v)).toEqual([undefined, undefined]);
    unread(v, 2, 2, 1_000);
    expect(chip(v)).toEqual([2, 1_000]);
    unread(v, 3, 5, 1_000);
    expect(chip(v)).toEqual([5, 1_000]);
    unread(v, 4, 0, 0);
    expect(chip(v)).toEqual([undefined, undefined]);
  });

  it('is cleared by the agent\'s end, its interruption, a new start and its machine\'s start', () => {
    const v = emptyView();
    let pos = 1;
    started(v, pos++);
    unread(v, pos++, 2, 1_000);
    applyEvent(v, pos++, { producerId: 'n', body: 'agentExited', agentExited: { agentId: 'a', exitCode: 0 } });
    expect(chip(v)).toEqual([undefined, undefined]);
    unread(v, pos++, 3, 1_000); // an ended agent is told nothing
    expect(chip(v)).toEqual([undefined, undefined]);

    started(v, pos++);
    unread(v, pos++, 2, 1_000);
    started(v, pos++); // a new run of the same id
    expect(chip(v)).toEqual([undefined, undefined]);

    unread(v, pos++, 2, 1_000);
    applyEvent(v, pos++, { producerId: 'n', body: 'agentInterrupted', agentInterrupted: { agentId: 'a', kind: 'k', resumable: true, interruptedAtMs: 5 } });
    expect(chip(v)).toEqual([undefined, undefined]);

    started(v, pos++);
    unread(v, pos++, 2, 1_000);
    applyEvent(v, pos++, { producerId: 'n', body: 'nodeOnline', nodeOnline: { nodeId: 'n', hostname: 'laptop' } });
    expect(chip(v)).toEqual([undefined, undefined]);
    // The machine says it again after its agents' starts.
    started(v, pos++);
    unread(v, pos++, 2, 1_000);
    expect(chip(v)).toEqual([2, 1_000]);
  });

  it('comes only from the agent\'s own machine', () => {
    const v = emptyView();
    started(v, 1);
    started(v, 2, 'b', 'm');
    // Another machine names `a`: that is its own `m/a`, which does not run.
    unread(v, 3, 7, 1_000, 'a', 'm');
    expect(chip(v)).toEqual([undefined, undefined]);
    expect(chip(v, 'm/b')).toEqual([undefined, undefined]);
  });

  it('is read from the hub\'s snapshot for a running agent only', () => {
    const s = fromSnapshot({ agents: [
      { agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, unreadMessages: 3, unreadSinceMs: 2_000 },
      { agentId: 'n/b', nodeId: 'n', kind: 'k', running: false, unreadMessages: 4, unreadSinceMs: 2_000 },
    ] });
    expect(chip(s)).toEqual([3, 2_000]);
    expect(chip(s, 'n/b')).toEqual([undefined, undefined]);
  });

  it('shows a time in the future as now', () => {
    expect(unreadOf(2, 9_000, 5_000)).toEqual({ count: 2, sinceMs: 5_000 });
    expect(unreadOf(2, 4_000, 5_000)).toEqual({ count: 2, sinceMs: 4_000 });
    expect(unreadOf(0, 4_000, 5_000)).toBeUndefined();
    const v = emptyView();
    started(v, 1);
    const ahead = Date.now() + 3_600_000;
    unread(v, 2, 1, ahead);
    const [, since] = chip(v) ?? [];
    expect(since).toBeLessThanOrEqual(Date.now());
  });
});

it('keeps only a known wake reason for current unread mail from the reporting node', () => {
  const v = fromSnapshot({ agents: [
    { agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, unreadMessages: 2, unreadWakeReason: 1 },
  ] });
  const reason = () => tiles(v)[0]?.unreadWakeReason;
  expect(reason()).toBe(1);
  applyEvent(v, 1, { producerId: 'n', body: 'agentUnreadChanged', agentUnreadChanged: { agentId: 'a', count: 2, wakeReason: 4 } });
  expect(reason()).toBe(4);
  expect(unreadOf(1, 0, 0, [], 999)?.reason).toBeUndefined();
  unread(v, 2, 2, 10);
  expect(reason()).toBeUndefined();
  expect(unreadOf(0, 0, 0, [], 1)).toBeUndefined();
});

it('takes a known wake outcome from a snapshot or the reporting node and clears it with the count', () => {
  const v = fromSnapshot({ agents: [
    { agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, unreadMessages: 2, unreadWakeOutcome: 1 },
  ] });
  const outcome = () => tiles(v)[0]?.unreadWakeOutcome;
  expect(outcome()).toBe(1);
  const mail = (pos: number, producerId: string) => applyEvent(v, pos, {
    producerId, body: 'agentUnreadChanged', agentUnreadChanged: { agentId: 'a', count: 2, wakeOutcome: 2 },
  });
  mail(1, 'other');
  expect(outcome()).toBe(1);
  mail(2, 'n');
  expect(outcome()).toBe(2);
  expect(unreadOf(1, 0, 0, [], 4, 999)?.outcome).toBeUndefined();
  unread(v, 3, 0, 0);
  expect(outcome()).toBeUndefined();
});

it('reads a run that said its wake began a turn as started, and lets a host answer for itself', () => {
  const v = fromSnapshot({ agents: [
    { agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, unreadMessages: 2, unreadWakeTurn: 1 },
  ] });
  const outcome = () => tiles(v)[0]?.unreadWakeOutcome;
  expect(outcome()).toBe(1);
  const mail = (pos: number, more: object) => applyEvent(v, pos, {
    producerId: 'n', body: 'agentUnreadChanged', agentUnreadChanged: { agentId: 'a', count: 2, ...more },
  });
  mail(1, {});
  expect(outcome()).toBeUndefined();
  mail(2, { wakeTurn: 1 });
  expect(outcome()).toBe(1);
  mail(3, { wakeTurn: 1, wakeOutcome: 2 });
  expect(outcome()).toBe(2);
  // A value from a newer machine says nothing here.
  mail(4, { wakeTurn: 2 });
  expect(outcome()).toBeUndefined();
  mail(5, { count: 0, wakeTurn: 1 });
  expect(outcome()).toBeUndefined();
});

it('drops only the reason on a link change and ignores an older link closing', () => {
  const v = emptyView();
  const link = (pos: number, up: boolean, generation: number) => applyEvent(v, pos, { producerId: 'hub', body: 'nodeLink', nodeLink: { nodeId: 'n', up, generation } });
  const mail = (pos: number) => applyEvent(v, pos, { producerId: 'n', body: 'agentUnreadChanged', agentUnreadChanged: { agentId: 'a', count: 2, wakeReason: 4 } });
  link(1, true, 2);
  started(v, 2);
  mail(3);
  link(4, false, 1);
  expect(v.agents.get('n/a')?.unread?.reason).toBe(4);
  link(5, false, 2);
  expect(v.agents.get('n/a')?.unread).toEqual({ count: 2, sinceMs: 0 });
  link(6, true, 3);
  mail(7);
  link(8, true, 4);
  expect(v.agents.get('n/a')?.unread?.reason).toBeUndefined();
});

it('says what stands in an idle agent’s way in place of the reason, from a snapshot or its node, and clears it with the link', () => {
  const v = fromSnapshot({ agents: [
    { agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, unreadMessages: 2, unreadBox: 1 },
  ] });
  const reason = () => tiles(v)[0]?.unreadWakeReason;
  expect(reason()).toBe(6);
  const mail = (pos: number, box: number, wakeReason = 0) => applyEvent(v, pos, {
    producerId: 'n', body: 'agentUnreadChanged', agentUnreadChanged: { agentId: 'a', count: 2, box, wakeReason },
  });
  mail(1, 2, 4);
  expect(reason()).toBe(7);
  mail(2, 99, 4);
  expect(reason()).toBe(4);
  const link = (pos: number, up: boolean) => applyEvent(v, pos, { producerId: 'hub', body: 'nodeLink', nodeLink: { nodeId: 'n', up, generation: 9 } });
  link(3, true);
  mail(4, 1);
  expect(reason()).toBe(6);
  link(5, false);
  expect(reason()).toBeUndefined();
  expect(unreadOf(0, 0, 0, [], 0, 0, 1)).toBeUndefined();
});
