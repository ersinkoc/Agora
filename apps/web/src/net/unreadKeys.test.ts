// ADR-0147 Amendment B (t-3966, window step): Team chat's unread total counts one post once. The node sends an opaque key for each of
// an agent's newest unread items (at most 64), the same for every copy of one post on any machine; the window counts each key once over
// the agents it shows, plus each agent's items past its keys (all of them from a node that sends none). The per-agent chip is unchanged.
import Long from 'long';
import { describe, expect, it } from 'vitest';
import { teamUnread } from '../components/UnreadChip';
import { PLACES } from '../shell/places';
import type { PanelState } from '../layout/panels';
import { applyEvent, emptyView, fromSnapshot, tiles, unreadKeysOf, unreadOf } from './view';

type Agent = { unreadMessages?: number; unreadKeys?: readonly string[]; closed?: boolean };
const POST1 = '11111111111111111';
const POST2 = '22222222222222222';

describe('Team chat\'s unread total', () => {
  it('counts one post to three agents on two machines once, and two posts twice', () => {
    const three = (keys: string[]): Agent[] => [1, 2, 3].map(() => ({ unreadMessages: keys.length, unreadKeys: keys }));
    expect(teamUnread(three([POST1]))).toBe(1);
    expect(teamUnread(three([POST1, POST2]))).toBe(2);
  });

  it('keeps a post until every agent that holds it has read it', () => {
    const fleet: Agent[] = [{ unreadMessages: 2, unreadKeys: [POST1, POST2] }, { unreadMessages: 0 }, { unreadMessages: 2, unreadKeys: [POST1, POST2] }];
    expect(teamUnread(fleet)).toBe(2);
    expect(teamUnread([{ unreadMessages: 0 }, { unreadMessages: 0 }, { unreadMessages: 0 }])).toBe(0);
  });

  it('counts a direct message beside a channel post as one more', () => {
    expect(teamUnread([{ unreadMessages: 2, unreadKeys: [POST1, '987654321'] }, { unreadMessages: 1, unreadKeys: [POST1] }])).toBe(2);
  });

  it('adds the whole count of an agent whose node sends no keys, and the items past an agent\'s 64 keys', () => {
    expect(teamUnread([{ unreadMessages: 1, unreadKeys: [POST1] }, { unreadMessages: 3 }])).toBe(4);
    const many = Array.from({ length: 64 }, (_, i) => String(1000 + i));
    expect(teamUnread([{ unreadMessages: 70, unreadKeys: many }])).toBe(70);
    expect(teamUnread([{ unreadMessages: 70, unreadKeys: many }, { unreadMessages: 1, unreadKeys: [many[0]!] }])).toBe(70);
  });

  it('leaves out a closed agent', () => {
    expect(teamUnread([{ unreadMessages: 4, closed: true }, { unreadMessages: 1, unreadKeys: [POST1] }])).toBe(1);
  });

  it('is the Team chat badge (and so the status bar\'s count)', () => {
    const fleet = [1, 2, 3].map((i) => ({ id: `n/a${i}`, name: `a${i}`, machine: 'n', workspace: '/w', preview: '', state: 'idle' as const, accent: '', unreadMessages: 1, unreadKeys: [POST1] }));
    const state = { fleet, machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' } as unknown as PanelState;
    expect(PLACES.find((p) => p.id === 'chat')?.count?.(state)).toBe(1);
  });
});

describe('an agent\'s unread keys', () => {
  it('keep a fixed64 exactly, past 2^53, each once and at most the count and 64', () => {
    const big = Long.fromString('18446744073709551615', true);
    const near = Long.fromString('18446744073709551614', true);
    expect(unreadKeysOf([big, near, big], 64)).toEqual(['18446744073709551615', '18446744073709551614']);
    expect(unreadKeysOf([BigInt('9007199254740993'), 7], 64)).toEqual(['9007199254740993', '7']);
    expect(unreadOf(1, 5, 10, [big, near])?.keys).toEqual(['18446744073709551615']);
    expect(unreadOf(3, 5, 10, [])).toEqual({ count: 3, sinceMs: 5 });
    expect(unreadKeysOf(Array.from({ length: 70 }, (_, i) => i + 1), 64)).toHaveLength(64);
  });

  it('come from the snapshot and from the machine\'s change, on the agent\'s tile', () => {
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'n', body: 'agentStarted', agentStarted: { agentId: 'a', nodeId: 'n', kind: 'k' } });
    applyEvent(v, 2, { producerId: 'n', body: 'agentUnreadChanged', agentUnreadChanged: { agentId: 'a', count: 2, oldestAtMs: 1_000, keys: [Long.fromString(POST1, true), Long.fromString(POST2, true)] } });
    expect(tiles(v).find((x) => x.id === 'n/a')?.unreadKeys).toEqual([POST1, POST2]);
    applyEvent(v, 3, { producerId: 'n', body: 'agentUnreadChanged', agentUnreadChanged: { agentId: 'a', count: 1, oldestAtMs: 1_000 } });
    expect(tiles(v).find((x) => x.id === 'n/a')?.unreadKeys).toBeUndefined();

    const s = fromSnapshot({ pos: 5, nodes: [{ nodeId: 'n', hostname: 'laptop', online: true }],
      agents: [{ agentId: 'n/a', nodeId: 'n', kind: 'k', running: true, unreadMessages: 2, unreadSinceMs: 1_000, unreadKeys: [Long.fromString(POST1, true)] }] });
    expect(tiles(s).find((x) => x.id === 'n/a')?.unreadKeys).toEqual([POST1]);
  });
});
