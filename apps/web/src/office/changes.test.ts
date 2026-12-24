import { describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import type { ApprovalModel, BoardModel, MessageModel } from '../net/view';
import { CHANGE_FEED_LIMIT, CHANGE_WINDOW_MS, campusChanges, clipText, diffChanges, mergeChanges, messageChanges, notListed, officeSnapshot, seedChanges } from './changes';

const agent = (id: string, state: AgentTileModel['state'], since: number): AgentTileModel =>
  ({ id, name: id, machine: 'm', workspace: '/w', state, accent: '', preview: '', since });
const board = (tasks: BoardModel['tasks']): BoardModel => ({ projectId: 'p', project: 'Project', folders: [], leases: [], tasks });
const approval = (id: string, agentId: string): ApprovalModel =>
  ({ id, node: 'm', localId: id, agentId, agentName: agentId, action: 'run', detail: '', expiresAtMs: 0 });

describe('the Office change feed', () => {
  it('seeds the changes a window can date: recent states, claimed tasks and pending requests', () => {
    const now = 100_000;
    const snapshot = officeSnapshot(
      [agent('m/a', 'working', now - 2_000), agent('m/old', 'idle', now - CHANGE_WINDOW_MS - 1)],
      [board([{ id: 't-1', title: 'Fix', status: 'claimed', owner: 'a', ownerId: 'm/a', claimAt: now - 1_000 },
        { id: 't-2', title: 'Old', status: 'claimed', owner: 'a', ownerId: 'm/a', claimAt: now - CHANGE_WINDOW_MS - 1 }])],
      [approval('m/ok', 'm/a')],
    );
    const feed = seedChanges(snapshot, now);
    expect(feed.map((change) => change.kind).sort()).toEqual(['approval', 'state', 'task']);
    expect(feed.find((change) => change.kind === 'state')?.agentId).toBe('m/a');
    expect(feed.find((change) => change.kind === 'task')?.taskId).toBe('p/t-1');
    expect(feed.every((change) => change.atMs >= now - CHANGE_WINDOW_MS || change.kind === 'approval')).toBe(true);
  });

  it('records a turned state, a moved task and a new request, and nothing when nothing moved', () => {
    const before = officeSnapshot([agent('m/a', 'working', 1)], [board([{ id: 't', title: 'Fix', status: 'open', owner: '' }])], []);
    const after = officeSnapshot([agent('m/a', 'needs-you', 2)],
      [board([{ id: 't', title: 'Fix', status: 'claimed', owner: 'a', ownerId: 'm/a' }])], [approval('m/ok', 'm/a')]);
    const changes = diffChanges(before, after, 50);
    expect(changes.map((change) => [change.kind, change.agentId, change.status])).toEqual([
      ['state', 'm/a', undefined],
      ['task', 'm/a', 'claimed'],
      ['approval', 'm/a', undefined],
    ]);
    expect(diffChanges(after, after, 60)).toEqual([]);
  });

  it('keeps one entry per change, newest first, bounded', () => {
    const one = { key: 'state:a:idle:1', kind: 'state' as const, atMs: 1, agentId: 'm/a', state: 'idle' as const };
    const two = { key: 'task:p/t:done:2', kind: 'task' as const, atMs: 2, taskId: 'p/t', status: 'done' as const };
    const three = { key: 'approval:m/ok', kind: 'approval' as const, atMs: 3, agentId: 'm/a' };
    expect(mergeChanges([one, two], [two, three], 2).map((change) => change.key)).toEqual(['approval:m/ok', 'task:p/t:done:2']);
    expect(mergeChanges([one], [one], 5)).toEqual([one]);
  });

  it('keeps two distinct messages that have the same time and route', () => {
    const message = (body: string): MessageModel =>
      ({ from: 'alpha', to: 'beta', body, atMs: 1_000, crossMachine: false, fromId: 'm/a', toId: 'm/b' });
    const rows = messageChanges([message('first'), message('second')], 2_000);
    expect(rows).toHaveLength(2);
    const merged = mergeChanges([], rows);
    expect(merged).toHaveLength(2);
    expect(new Set(merged.map((row) => row.text))).toEqual(new Set(['first', 'second']));
  });

  // t-2949: the round-2 audit saw every pending request as "Needs you · 0 sec" right after the window opened.
  it('dates a pending request by when its agent began to need you, never by when the window opened', () => {
    const now = 1_000_000;
    const asked = now - 5 * 60_000;
    const seeded = seedChanges(officeSnapshot([agent('m/a', 'needs-you', asked), agent('m/b', 'working', now - 1_000)], [],
      [approval('m/ok', 'm/a'), approval('m/odd', 'm/b')]), now);
    const ask = seeded.find((change) => change.key === 'approval:m/ok');
    expect(ask?.atMs).toBe(asked);
    expect(ask?.undated).toBeUndefined();
    const odd = seeded.find((change) => change.key === 'approval:m/odd');
    expect(odd?.undated).toBe(true);
    expect(odd?.atMs).toBe(0);
    expect(seeded.some((change) => change.atMs === now)).toBe(false);
    // A request that arrives while the window is open is dated by its agent's state too, never later than when it was seen.
    const before = officeSnapshot([agent('m/a', 'working', 1)], [], []);
    const after = officeSnapshot([agent('m/a', 'needs-you', asked)], [], [approval('m/ok', 'm/a')]);
    expect(diffChanges(before, after, now).find((change) => change.kind === 'approval')?.atMs).toBe(asked);
  });

  it('dates a request by its own time when the hub says it, even when its agent needs you for another reason', () => {
    const now = 1_000_000;
    const own = (id: string, agentId: string, requestedAtMs: number): ApprovalModel => ({ ...approval(id, agentId), requestedAtMs });
    // m/a's needs-you state began later than its first request (another request came and went); m/b is not in needs-you at all.
    const seeded = seedChanges(officeSnapshot([agent('m/a', 'needs-you', now - 60_000), agent('m/b', 'working', now - 1_000)], [],
      [own('m/one', 'm/a', now - 4 * 60_000), own('m/two', 'm/b', now - 2 * 60_000)]), now);
    expect(seeded.find((change) => change.key === 'approval:m/one')?.atMs).toBe(now - 4 * 60_000);
    const two = seeded.find((change) => change.key === 'approval:m/two');
    expect([two?.atMs, two?.undated]).toEqual([now - 2 * 60_000, undefined]);
  });

  it('keeps one state row per agent, and none for a needs-you state its request already says', () => {
    const flips = [
      { key: 'state:m/a:working:1', kind: 'state' as const, atMs: 1, agentId: 'm/a', state: 'working' as const },
      { key: 'state:m/a:idle:2', kind: 'state' as const, atMs: 2, agentId: 'm/a', state: 'idle' as const },
      { key: 'state:m/b:needs-you:3', kind: 'state' as const, atMs: 3, agentId: 'm/b', state: 'needs-you' as const },
      { key: 'approval:m/ok', kind: 'approval' as const, atMs: 3, agentId: 'm/b' },
      { key: 'task:p/t:claimed:4', kind: 'task' as const, atMs: 4, agentId: 'm/a', taskId: 'p/t', status: 'claimed' as const },
    ];
    expect(mergeChanges([], flips).map((change) => change.key)).toEqual(['task:p/t:claimed:4', 'approval:m/ok', 'state:m/a:idle:2']);
  });

  it('does not let an answered approval in the feed hide a later needs-you state', () => {
    const at = (state: 'working' | 'needs-you', since: number, approvals: ApprovalModel[] = []) =>
      officeSnapshot([agent('m/a', state, since)], [], approvals);
    const asked = at('needs-you', 100, [approval('m/ok', 'm/a')]);
    const working = at('working', 200);
    let feed = mergeChanges([], diffChanges(at('working', 0), asked, 100), CHANGE_FEED_LIMIT, new Set());
    feed = mergeChanges(feed, diffChanges(asked, working, 200), CHANGE_FEED_LIMIT, new Set());
    const later = at('needs-you', 300);
    const fresh = diffChanges(working, later, 300);
    const next = mergeChanges(feed, fresh, CHANGE_FEED_LIMIT, new Set());
    const needs = (rows: readonly { kind: string; state?: string; atMs: number }[]) =>
      rows.some((change) => change.kind === 'state' && change.state === 'needs-you' && change.atMs === 300);
    expect(needs(next)).toBe(true);
    expect(needs(campusChanges(notListed(next, new Set()), [], 300, CHANGE_FEED_LIMIT, new Set()))).toBe(true);
    // A still-pending approval for the agent does suppress the duplicate state row.
    expect(needs(mergeChanges(feed, fresh, CHANGE_FEED_LIMIT, new Set(['m/a'])))).toBe(false);
  });

  it('lists the recent messages on campus, dated by themselves, beside the changes', () => {
    const now = 1_000_000;
    const message = (atMs: number, body: string): MessageModel =>
      ({ from: 'alpha', to: 'beta', body, atMs, crossMachine: false, fromId: 'm/a', toId: 'm/b' });
    const rows = messageChanges([message(now - 120_000, 'first line\nsecond'), message(now - CHANGE_WINDOW_MS - 1, 'old')], now);
    expect(rows).toEqual([{ key: `message:${now - 120_000}:${JSON.stringify(['m/a', 'm/b', 'first line\nsecond'])}`, kind: 'message', atMs: now - 120_000, agentId: 'm/a',
      from: 'alpha', to: 'beta', text: 'first line' }]);
    const state = { key: 'state:m/c:idle:5', kind: 'state' as const, atMs: now - 60_000, agentId: 'm/c', state: 'idle' as const };
    expect(campusChanges([state], [message(now - 120_000, 'hi')], now).map((change) => change.kind)).toEqual(['state', 'message']);
  });
});

// Office round 5: Campus's "Just now" does not repeat the "Needs you" list right above it.
describe('notListed', () => {
  it('leaves out the needs-you turn and the requests of an agent Needs you lists, and keeps everything else', () => {
    const feed = [
      { key: 'state:m/a:needs-you:5', kind: 'state' as const, atMs: 5, agentId: 'm/a', state: 'needs-you' as const },
      { key: 'approval:m/p1', kind: 'approval' as const, atMs: 5, agentId: 'm/a', action: 'run' },
      { key: 'state:m/a:working:4', kind: 'state' as const, atMs: 4, agentId: 'm/a', state: 'working' as const },
      { key: 'state:m/b:needs-you:3', kind: 'state' as const, atMs: 3, agentId: 'm/b', state: 'needs-you' as const },
      { key: 'task:p/t-1:claimed', kind: 'task' as const, atMs: 2, agentId: 'm/a', title: 'Fix it', status: 'claimed' as const },
    ];
    expect(notListed(feed, new Set(['m/a'])).map((change) => change.key))
      .toEqual(['state:m/a:working:4', 'state:m/b:needs-you:3', 'task:p/t-1:claimed']);
    expect(notListed(feed, new Set())).toBe(feed);
  });
});

// Audit round 3: a message in "Just now" is cut after a word, with an ellipsis, never inside a character.
describe('clipText', () => {
  it('keeps a short text whole', () => {
    expect(clipText('Good catch.', 80)).toBe('Good catch.');
    expect(clipText('x'.repeat(80), 80)).toBe('x'.repeat(80));
  });
  it('cuts after the last word that fits, with an ellipsis, within the bound', () => {
    const text = 'Yes - I will read it after the install guide update. The quota numbers differ from the spec.';
    const cut = clipText(text, 80);
    expect(cut).toBe('Yes - I will read it after the install guide update. The quota numbers differ…');
    expect([...cut].length).toBeLessThanOrEqual(80);
  });
  it('cuts a long word where the bound falls when no word ends late enough', () => {
    expect(clipText(`a ${'b'.repeat(100)}`, 10)).toBe(`a ${'b'.repeat(7)}…`);
  });
  it('never splits a surrogate pair', () => {
    const cut = clipText('🙂'.repeat(20), 10);
    expect(cut).toBe(`${'🙂'.repeat(9)}…`);
  });
  it('counts the last word in code points, not UTF-16 units', () => {
    // Twelve kept code points (7 emoji, a space, 4 letters); the word ends before the last third begins.
    expect(clipText(`${'🙂'.repeat(7)} abcdefgh`, 13)).toBe(`${'🙂'.repeat(7)} abcd…`);
  });
});
