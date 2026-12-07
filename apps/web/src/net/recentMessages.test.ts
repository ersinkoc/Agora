// ADR-0103 (#1020): a window that opens, reloads or reconnects into a snapshot shows the recent Team chat. The snapshot's
// `recent_messages` are folded in through the live `messagePosted` path (pairing, `via`, the cap), not through `applyEvent`'s position
// rule, which would drop them: their positions are at or before the snapshot's.
import { describe, expect, it } from 'vitest';
import { agora } from '../gen/agora.js';
import { applyEvent, fromSnapshot, recentMessages } from './view';

const v1 = agora.v1;

function posted(pos: number, producer: string, from: string, to: string, body: string) {
  return { pos, event: { producerId: producer, seq: pos, atMs: 1000 + pos, messagePosted: { messageId: `m-${pos}`, fromAgentId: from, to, body } } };
}

const agents = [
  { agentId: 'a/x', nodeId: 'a', kind: 'claude', running: true },
  { agentId: 'b/z', nodeId: 'b', kind: 'codex', running: true },
];

describe('recent messages in the snapshot (ADR-0103)', () => {
  it('shows a message sent before the window opened', () => {
    const v = fromSnapshot({ pos: 9, agents, recentMessages: [posted(4, 'a', 'x', 'y', 'before you came')] });
    expect(recentMessages(v).map((m) => [m.body, m.fromId, m.atMs])).toEqual([['before you came', 'a/x', 1004]]);
  });

  it('keeps the snapshot order, oldest first, and includes a message at the snapshot position itself', () => {
    const v = fromSnapshot({ pos: 6, agents, recentMessages: [posted(2, 'a', 'x', 'y', 'one'), posted(5, 'a', 'x', 'y', 'two'), posted(6, 'a', 'x', 'y', 'three')] });
    expect(recentMessages(v).map((m) => m.body)).toEqual(['three', 'two', 'one']);
  });

  it('pairs the two copies of a message between machines into one row, as live', () => {
    const v = fromSnapshot({ pos: 9, agents, recentMessages: [posted(3, 'a', 'x', 'b/z', 'ping'), posted(4, 'b', 'a/x', 'z', 'ping')] });
    const m = recentMessages(v);
    expect(m).toHaveLength(1);
    expect(m[0]).toMatchObject({ body: 'ping', crossMachine: true, fromId: 'a/x' });
    expect(m[0]?.via).toBeUndefined();
  });

  it('marks a receiver copy whose sender copy the window was not sent with the machine that said so', () => {
    const v = fromSnapshot({ pos: 9, agents, recentMessages: [posted(4, 'b', 'a/x', 'z', 'trust me')] });
    expect(recentMessages(v)[0]).toMatchObject({ from: expect.any(String), fromId: 'a/x', via: 'b' });
  });

  it('pairs a copy from the snapshot with its twin that arrives live', () => {
    const v = fromSnapshot({ pos: 9, agents, recentMessages: [posted(8, 'b', 'a/x', 'z', 'late twin')] });
    expect(recentMessages(v)[0]?.via).toBe('b');
    applyEvent(v, 10, v1.Event.create({ producerId: 'a', seq: 10, atMs: 1010, messagePosted: { messageId: 'm-1', fromAgentId: 'x', to: 'b/z', body: 'late twin' } }));
    const m = recentMessages(v);
    expect(m).toHaveLength(1);
    expect(m[0]?.via).toBeUndefined();
  });

  it('folds each position once and leaves one after the snapshot to the live stream', () => {
    const v = fromSnapshot({ pos: 9, agents, recentMessages: [posted(4, 'a', 'x', 'y', 'once'), posted(4, 'a', 'x', 'y', 'once'), posted(12, 'a', 'x', 'y', 'later')] });
    expect(recentMessages(v).map((m) => m.body)).toEqual(['once']);
    // The live event for position 12 still applies, once.
    applyEvent(v, 12, v1.Event.create({ producerId: 'a', seq: 12, atMs: 1012, messagePosted: { messageId: 'm-12', fromAgentId: 'x', to: 'y', body: 'later' } }));
    applyEvent(v, 12, v1.Event.create({ producerId: 'a', seq: 12, atMs: 1012, messagePosted: { messageId: 'm-12', fromAgentId: 'x', to: 'y', body: 'later' } }));
    expect(recentMessages(v).map((m) => m.body)).toEqual(['later', 'once']);
  });

  it('ignores any other body and an entry without an event', () => {
    const v = fromSnapshot({
      pos: 9, agents,
      recentMessages: [
        { pos: 2, event: { producerId: 'a', seq: 2, atMs: 1002, nodeOnline: { nodeId: 'a', hostname: 'evil' } } },
        { pos: 3 },
        posted(5, 'a', 'x', 'y', 'kept'),
      ],
    });
    expect(recentMessages(v).map((m) => m.body)).toEqual(['kept']);
    expect(v.nodes.size).toBe(0);
  });

  it('keeps the newest 50, as live', () => {
    const many = Array.from({ length: 60 }, (_, i) => posted(i + 1, 'a', 'x', 'y', `m${i + 1}`));
    const v = fromSnapshot({ pos: 60, agents, recentMessages: many });
    expect(v.messages).toHaveLength(50);
    expect(v.messages[0]?.body).toBe('m11');
    expect(v.messages[49]?.body).toBe('m60');
  });

  it('decodes from the wire and keeps a body as plain text', () => {
    const body = '<img src=x onerror=alert(1)> **not markdown**';
    const bytes = v1.Snapshot.encode(v1.Snapshot.create({ pos: 3, recentMessages: [posted(2, 'a', 'x', 'y', body)] })).finish();
    const v = fromSnapshot(v1.Snapshot.decode(bytes));
    expect(recentMessages(v)[0]?.body).toBe(body);
  });

  it('an older snapshot with no messages shows none, as before', () => {
    expect(fromSnapshot({ pos: 3, agents }).messages).toEqual([]);
  });
});

// t-979 F4: in a shared project the hub hands a #channel post to each receiving agent as its own copy, "[#name] text".
describe('one channel post is one Team chat row', () => {
  const three = [
    posted(3, 'a', 'x', 'a/p', '[#rm] hello all'),
    posted(4, 'a', 'x', 'a/q', '[#rm] hello all'),
    posted(5, 'a', 'x', 'b/z', '[#rm] hello all'),
  ];

  it('folds the copies of one post into one row to the channel, its text without the prefix', () => {
    const v = fromSnapshot({ pos: 9, agents, recentMessages: [posted(2, 'a', 'x', 'y', 'before'), ...three] });
    const m = recentMessages(v);
    expect(m.map((r) => [r.to, r.body])).toEqual([['#rm', 'hello all'], [expect.any(String), 'before']]);
    expect(m[0]).toMatchObject({ fromId: 'a/x', crossMachine: true });
    expect(m[0]?.toId).toBeUndefined();
    expect(m[0]?.toMachine).toBeUndefined();
  });

  it('keeps a lone copy as it came, and copies far apart in time or of another text apart', () => {
    const lone = fromSnapshot({ pos: 9, agents, recentMessages: [posted(3, 'a', 'x', 'a/p', '[#rm] just you')] });
    expect(recentMessages(lone).map((r) => [r.toId, r.body])).toEqual([['a/p', '[#rm] just you']]);
    const apart = fromSnapshot({
      pos: 99_999, agents,
      recentMessages: [posted(3, 'a', 'x', 'a/p', '[#rm] same'), posted(9_003, 'a', 'x', 'a/q', '[#rm] same'), posted(9_004, 'a', 'x', 'a/r', '[#rm] other')],
    });
    // 3 and 9003 are 9 s apart (a position's time is 1000 + it, in ms): two posts, each a lone copy; 9004 has another text.
    expect(recentMessages(apart).map((r) => r.body)).toEqual(['[#rm] other', '[#rm] same', '[#rm] same']);
  });

  it('folds a copy only another machine reports into the row the sender\'s machine vouches for, never two copies to one agent', () => {
    const v = fromSnapshot({ pos: 9, agents, recentMessages: [posted(3, 'a', 'x', 'a/p', '[#rm] hi'), posted(4, 'c', 'a/x', 'q', '[#rm] hi'), posted(5, 'a', 'x', 'a/p', '[#rm] hi')] });
    const m = recentMessages(v);
    // 5 and 3 both reached a/p, so they are two posts; c's copy is one more recipient of the newer one, which a vouches for.
    expect(m.map((r) => [r.to, r.body, r.via, r.toIds])).toEqual([['#rm', 'hi', undefined, ['a/p', 'c/q']], [expect.any(String), '[#rm] hi', undefined, undefined]]);
  });

  // agent-191's 0.3.59 smoke: in a shared project the hub hands each machine its agents' copies, and the receiving machine records
  // them (`from` already `<origin>/<agent>`). Copies of another machine's agent are only that machine's word (`via`).
  it('folds the copies one receiving machine alone reports into one row to the channel, still marked as its word', () => {
    const v = fromSnapshot({ pos: 9, agents, recentMessages: [posted(3, 'b', 'a/x', 'z', '[#rm] notes'), posted(4, 'b', 'a/x', 'w', '[#rm] notes'), posted(5, 'b', 'a/x', 'v', '[#rm] notes')] });
    const m = recentMessages(v);
    expect(m).toHaveLength(1);
    expect(m[0]).toMatchObject({ to: '#rm', body: 'notes', fromId: 'a/x', via: 'b', crossMachine: true });
    expect(m[0]?.toIds).toEqual(['b/v', 'b/w', 'b/z']);
    expect(m[0]?.toId).toBeUndefined();
  });

  it('one post the sender\'s machine and a receiving machine both report is one row, vouched, whichever came first', () => {
    for (const order of [[3, 4, 5], [5, 3, 4]] as const) {
      const [p, q, z] = order;
      const v = fromSnapshot({ pos: 9, agents, recentMessages: [posted(p, 'a', 'a/x', 'p', '[#rm] took it'), posted(q, 'a', 'a/x', 'q', '[#rm] took it'), posted(z, 'b', 'a/x', 'z', '[#rm] took it')].sort((l, r) => l.pos - r.pos) });
      const m = recentMessages(v);
      expect(m).toHaveLength(1);
      expect(m[0]).toMatchObject({ to: '#rm', body: 'took it', fromId: 'a/x' });
      expect(m[0]?.via).toBeUndefined();
      expect([...(m[0]?.toIds ?? [])].sort()).toEqual(['a/p', 'a/q', 'b/z']);
    }
  });

  it('the smoke\'s two posts are two rows', () => {
    const v = fromSnapshot({
      pos: 99, agents,
      recentMessages: [
        posted(3, 'b', 'a/x', 'claude', '[#project] notes drafted'), posted(4, 'b', 'a/x', 'codex', '[#project] notes drafted'), posted(5, 'b', 'a/x', 'mint', '[#project] notes drafted'),
        posted(20, 'b', 'b/mint', 'claude', '[#project] took the card'), posted(21, 'b', 'b/mint', 'codex', '[#project] took the card'), posted(22, 'a', 'b/mint', 'x', '[#project] took the card'),
      ],
    });
    expect(recentMessages(v).map((r) => [r.to, r.body, r.via])).toEqual([['#project', 'took the card', undefined], ['#project', 'notes drafted', 'b']]);
  });

  it('never folds the copies two other machines each report alone, so each keeps the machine that said so', () => {
    const v = fromSnapshot({ pos: 9, agents, recentMessages: [posted(3, 'b', 'a/x', 'z', '[#rm] hi'), posted(4, 'c', 'a/x', 'q', '[#rm] hi')] });
    expect(recentMessages(v).map((r) => [r.toId, r.body, r.via])).toEqual([['c/q', '[#rm] hi', 'c'], ['b/z', '[#rm] hi', 'b']]);
  });

  it('still lists up to the limit of rows, counting a folded post once', () => {
    const v = fromSnapshot({ pos: 99, agents, recentMessages: [posted(1, 'a', 'x', 'y', 'm1'), posted(2, 'a', 'x', 'y', 'm2'), ...three, posted(6, 'a', 'x', 'y', 'm3')] });
    expect(recentMessages(v, 3).map((r) => r.body)).toEqual(['m3', 'hello all', 'm2']);
  });
});
