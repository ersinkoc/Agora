// t-4360: Team chat's rooms and conversations. Every held message is in All messages; a room holds its project's, a conversation only
// what two agents wrote each other alone.
import { describe, expect, it } from 'vitest';
import { chatRooms, inChat, messageRoom, messageTalk, roomKey, talkKey } from './chatRooms';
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
