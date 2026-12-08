// t-4360: Team chat's rooms and conversations. Every held message is in All messages; a room holds its project's, a conversation only
// what two agents wrote each other alone.
import { describe, expect, it } from 'vitest';
import { chatRooms, chatUnread, inChat, messageRoom, messageTalk, projectNames, roomKey, talkKey } from './chatRooms';
import type { MessageModel } from './view';

const fleet = [
  { id: 'n1/a', projectId: 'github.com/acme/Shop.git#main', project: 'shop' },
  { id: 'n1/b', projectId: 'github.com/acme/shop#main', project: 'shop' },
  { id: 'n2/c', projectId: 'web', project: 'web-app' },
  { id: 'n2/d', projectId: 'web', project: 'web-app', closed: true },
  { id: 'n3/e', project: 'scratch' },
];
const msg = (over: Partial<MessageModel>): MessageModel => ({ from: 'x', to: 'y', body: 'hi', atMs: 1, crossMachine: false, ...over });
const direct = msg({ fromId: 'n1/b', toId: 'n1/a', atMs: 5 });
const channel = msg({ fromId: 'n1/a', to: '#shop', toIds: ['n1/b', 'n2/c'], atMs: 7 });
const loneCopy = msg({ fromId: 'n2/c', toId: 'n1/a', body: '[#build] green', atMs: 8 });
const person = msg({ to: '#team', toIds: ['n2/c'], atMs: 9, person: { messageId: 'p-1', personId: 'p', name: 'Deniz', delivered: 1, projectId: 'web', project: 'web-app' } });
const across = msg({ fromId: 'n2/c', toId: 'n1/b', atMs: 10 });
const gone = msg({ fromId: 'n9/z', toId: 'n9/y', atMs: 11 });
const toGone = msg({ fromId: 'n9/z', toId: 'n1/a', atMs: 12 });
const all = [direct, channel, loneCopy, person, across, gone, toGone];

describe('Team chat rooms', () => {
  it('makes one room per project of the open agents, folded as the hub folds a project id, plus any project a message belongs to', () => {
    const { rooms } = chatRooms(fleet, []);
    expect(rooms.map((r) => [r.project, r.agents])).toEqual([['shop', ['n1/a', 'n1/b']], ['web-app', ['n2/c']]]);
    expect(roomKey('github.com/acme/Shop.git#main')).toBe(roomKey('github.com/acme/shop#main'));
  });

  it('puts a message in its project: a person’s by where it went, an agent’s by its sender, else by a recipient; none it cannot place', () => {
    expect(messageRoom(person, fleet)).toBe('web');
    expect(messageRoom(across, fleet)).toBe('web');
    expect(messageRoom(toGone, fleet)).toBe('github.com/acme/shop#main');
    expect(messageRoom(gone, fleet)).toBeUndefined();
  });

  it('counts as a conversation only a direct message between two agents, never a channel post, a lone copy of one or a person’s post', () => {
    expect(messageTalk(direct)).toEqual(['n1/a', 'n1/b']);
    expect(messageTalk(channel)).toBeUndefined();
    expect(messageTalk(loneCopy)).toBeUndefined();
    expect(messageTalk(person)).toBeUndefined();
    expect(messageTalk(across)).toEqual(['n1/b', 'n2/c']);
  });

  it('lists the rooms and the conversations the most recent first', () => {
    const { rooms, talks } = chatRooms(fleet, all);
    expect(rooms.map((r) => r.project)).toEqual(['shop', 'web-app']);
    expect(talks.map((x) => x.key)).toEqual([talkKey('n1/a', 'n9/z'), talkKey('n9/y', 'n9/z'), talkKey('n1/b', 'n2/c'), talkKey('n1/a', 'n1/b')]);
  });

  it('shows a room’s, a conversation’s or an agent’s messages, and everything when none is chosen', () => {
    const shown = (key?: string) => all.filter(inChat(key, fleet).message).map((m) => m.atMs);
    expect(shown(undefined)).toEqual([5, 7, 8, 9, 10, 11, 12]);
    expect(shown(roomKey('github.com/acme/shop#main'))).toEqual([5, 7, 12]);
    expect(shown(roomKey('web'))).toEqual([8, 9, 10]);
    expect(shown(talkKey('n1/b', 'n1/a'))).toEqual([5]);
    expect(shown('n1/a')).toEqual([5, 8, 12]);
  });

  it('keeps every message the window holds somewhere besides All messages only where it can place it', () => {
    const placed = all.filter((m) => messageRoom(m, fleet) !== undefined || messageTalk(m) !== undefined);
    expect(placed.length).toBe(all.length);
  });
});

// t-4476 (R6-2, the round 5 close audit's gap 1): a room counts the unread messages written to the room (a channel post or a person's
// post), a conversation the direct ones between its two agents. An agent's unread are, as far as the window can tell, the newest
// `unreadMessages` of the held messages written to it since `unreadSinceMs` (no message says which item a count is).
describe('Team chat unread per room and conversation', () => {
  const you = (over: Record<string, unknown>) => ({ id: 'n1/a', projectId: 'github.com/acme/shop#main', project: 'shop', ...over });
  it('puts a direct message in its conversation, never in the room', () => {
    const u = chatUnread([you({ unreadMessages: 1, unreadSinceMs: 5 }), fleet[1]!], [direct]);
    expect(u.rooms.get(roomKey('github.com/acme/shop#main')) ?? 0).toBe(0);
    expect(u.talks.get(talkKey('n1/a', 'n1/b'))).toBe(1);
  });

  it('puts a channel post and a person\'s post in their room, and counts a post that reached several agents once', () => {
    const fl = [you({ unreadMessages: 1, unreadSinceMs: 7 }), { ...fleet[1]!, unreadMessages: 1, unreadSinceMs: 7 }, { ...fleet[2]!, unreadMessages: 2, unreadSinceMs: 7 }];
    const u = chatUnread(fl, [{ ...channel, toIds: ['n1/a', 'n1/b', 'n2/c'] }, person]);
    expect(u.rooms.get(roomKey('github.com/acme/shop#main'))).toBe(1);
    expect(u.rooms.get(roomKey('web'))).toBe(1);
    expect([...u.talks.values()]).toEqual([]);
  });

  it('takes only the newest as many as an agent has unread, from when the oldest came (a few seconds early for another clock)', () => {
    const older = msg({ fromId: 'n1/b', toId: 'n1/a', atMs: 1_000 });
    const newer = msg({ fromId: 'n1/b', toId: 'n1/a', atMs: 20_000 });
    const newest = msg({ fromId: 'n1/b', toId: 'n1/a', atMs: 30_000 });
    expect(chatUnread([you({ unreadMessages: 1, unreadSinceMs: 20_000 })], [older, newer, newest]).talks.get(talkKey('n1/a', 'n1/b'))).toBe(1);
    expect(chatUnread([you({ unreadMessages: 5, unreadSinceMs: 22_000 })], [older, newer, newest]).talks.get(talkKey('n1/a', 'n1/b'))).toBe(2);
    expect(chatUnread([you({ unreadMessages: 5, unreadSinceMs: 30_000 })], [older, newer, newest]).talks.get(talkKey('n1/a', 'n1/b'))).toBe(1);
  });

  it('counts nothing for a closed agent or one with nothing unread', () => {
    const u = chatUnread([you({ unreadMessages: 2, unreadSinceMs: 1, closed: true }), { ...fleet[1]!, unreadMessages: 0 }], [direct, channel]);
    expect(u.rooms.size + u.talks.size).toBe(0);
  });
});

describe('Team chat project names', () => {
  // t-4476: mac saw "Everyone in rev" in one browser and "Everyone in desk-rev" in another for one project in two machines' folders.
  const two = [
    { id: 'm1/a', projectId: 'github.com/o/rev#1', project: 'rev' },
    { id: 'm2/b', projectId: 'github.com/o/rev#1', project: 'desk-rev' },
  ];
  it('names a project the same whatever order its agents came in: the name most of them give, ties to the first in code-unit order', () => {
    expect(chatRooms(two, []).rooms.map((r) => r.project)).toEqual(['desk-rev']);
    expect(chatRooms([...two].reverse(), []).rooms.map((r) => r.project)).toEqual(['desk-rev']);
    const three = [...two, { id: 'm1/c', projectId: 'github.com/O/rev.git#1', project: 'rev' }];
    expect(projectNames(three).get(roomKey('github.com/o/rev#1'))).toBe('rev');
    expect(projectNames([...three].reverse()).get(roomKey('github.com/o/rev#1'))).toBe('rev');
  });

  it('names a room only messages place by the agents the window lists, closed ones included, before a person post\'s own name', () => {
    const fleet2 = [{ id: 'm1/a', projectId: 'p', project: 'zeta', closed: true }, { id: 'm2/b', projectId: 'p', project: 'alpha', closed: true }];
    const post = msg({ to: '#team', atMs: 3, person: { messageId: 'p-2', personId: 'p', name: 'D', delivered: 1, projectId: 'p', project: 'zeta' } });
    expect(chatRooms(fleet2, [post]).rooms.map((r) => r.project)).toEqual(['alpha']);
  });
});
