// t-4360 (R4-4, the round 3 close audit's gap 4): Team chat's rooms and conversations, as the place's second area lists them. A room is a
// project's "Everyone", the same target the composer offers (`recipients` in TeamChatComposer.tsx: one per project id, folded as the hub
// folds it); a conversation is what two agents wrote to each other alone. Every message the window holds is in All messages; a room holds
// the messages of its project (a person's post by the project it went to, an agent's by its sender's project, else a recipient's), a
// conversation only direct messages between its two agents (never a channel post, nor a lone copy of one). Pure: no React, no storage.
import type { AgentTileModel } from '../model';
import { foldProjectId } from '../terminal/typingGrant';
import type { NoticeRowModel } from './notices';
import { messageFor, type MessageModel } from './view';

/** A room or conversation as the place's item. Agent and project ids may hold '/', ':' and '#', never a line break. */
const ROOM = 'room\n';
const TALK = 'talk\n';
export const roomKey = (projectId: string): string => ROOM + foldProjectId(projectId);
export const talkKey = (a: string, b: string): string => TALK + [a, b].sort().join('\n');

/** A conversation key's two agents, if `key` is one. */
export function talkPair(key: string): [string, string] | undefined {
  if (!key.startsWith(TALK)) return undefined;
  const [a, b, ...rest] = key.slice(TALK.length).split('\n');
  return a && b && rest.length === 0 ? [a, b] : undefined;
}

export interface ChatRoom { key: string; projectId: string; project: string; agents: string[]; lastMs?: number }
export interface ChatTalk { key: string; a: string; b: string; lastMs: number; count: number }

type Fleet = readonly Pick<AgentTileModel, 'id' | 'projectId' | 'project' | 'closed'>[];
const CHANNEL_COPY = /^\[#[a-z0-9_-]{1,32}\] /;

/** The folded project a message belongs to, if the window can place it. */
export function messageRoom(m: MessageModel, fleet: Fleet): string | undefined {
  if (m.person) return foldProjectId(m.person.projectId);
  const project = (id?: string) => (id === undefined ? undefined : fleet.find((a) => a.id === id)?.projectId);
  const found = project(m.fromId) ?? [m.toId, ...(m.toIds ?? [])].map(project).find((p) => p !== undefined);
  return found === undefined ? undefined : foldProjectId(found);
}

/** The two agents a direct message is between (sorted), if it is one: from an agent to one other agent, not to a channel. */
export function messageTalk(m: MessageModel): [string, string] | undefined {
  if (m.person || m.fromId === undefined || m.toId === undefined || (m.toIds?.length ?? 0) > 0) return undefined;
  if (m.to.startsWith('#') || CHANNEL_COPY.test(m.body) || m.fromId === m.toId) return undefined;
  return [m.fromId, m.toId].sort() as [string, string];
}

/** t-4476: the name each project is shown by in Team chat (its rooms, the composer's Everyone), keyed by `roomKey`. The hub keeps no name
 *  for a project, and each machine names it after its own folder ("rev", "desk-rev"), so the name is the one most of the agents this window
 *  lists give it (closed ones too), ties to the first in code-unit order: the same in every window whatever order its agents came in. */
export function projectNames(fleet: readonly Pick<AgentTileModel, 'projectId' | 'project'>[]): Map<string, string> {
  const counts = new Map<string, Map<string, number>>();
  for (const a of fleet) {
    if (!a.projectId || !a.project) continue;
    const key = roomKey(a.projectId);
    const c = counts.get(key) ?? new Map<string, number>();
    c.set(a.project, (c.get(a.project) ?? 0) + 1);
    counts.set(key, c);
  }
  const names = new Map<string, string>();
  for (const [key, c] of counts) {
    let best: [string, number] | undefined;
    for (const [name, n] of c) if (!best || n > best[1] || (n === best[1] && name < best[0])) best = [name, n];
    if (best) names.set(key, best[0]);
  }
  return names;
}

/** The rooms (every project an open agent of the window is in, and any project a held message belongs to), the most recent first, then
 *  by name; and the conversations, the most recent first. */
export function chatRooms(fleet: Fleet, messages: readonly MessageModel[]): { rooms: ChatRoom[]; talks: ChatTalk[] } {
  const rooms = new Map<string, ChatRoom>();
  const names = projectNames(fleet);
  const room = (projectId: string, project?: string) => {
    const key = roomKey(projectId);
    const named = names.get(key) ?? project;
    const r = rooms.get(key) ?? { key, projectId, project: named || projectId, agents: [] };
    if (r.project === r.projectId && named) r.project = named;
    rooms.set(key, r);
    return r;
  };
  for (const a of fleet) if (a.projectId && !a.closed) room(a.projectId).agents.push(a.id);
  const talks = new Map<string, ChatTalk>();
  for (const m of messages) {
    const at = messageRoom(m, fleet);
    if (at !== undefined) {
      const r = room(m.person?.projectId ?? at, m.person?.project);
      r.lastMs = Math.max(r.lastMs ?? 0, m.atMs);
    }
    const pair = messageTalk(m);
    if (pair) {
      const key = talkKey(...pair);
      const t = talks.get(key) ?? { key, a: pair[0], b: pair[1], lastMs: 0, count: 0 };
      t.lastMs = Math.max(t.lastMs, m.atMs);
      t.count += 1;
      talks.set(key, t);
    }
  }
  return {
    rooms: [...rooms.values()].sort((x, y) => (y.lastMs ?? 0) - (x.lastMs ?? 0) || x.project.localeCompare(y.project)),
    talks: [...talks.values()].sort((x, y) => y.lastMs - x.lastMs),
  };
}

// A node's clock and the clock that stamped a message may differ by a little: a message this much older than an agent's oldest unread
// item may still be one of them (the count still caps what is taken).
const UNREAD_SKEW_MS = 5_000;
type UnreadFleet = readonly Pick<AgentTileModel, 'id' | 'projectId' | 'project' | 'closed' | 'unreadMessages' | 'unreadSinceMs'>[];

/** t-4476 (R6-2): how many held messages each room and conversation has that its agents have not read. No message says which item an
 *  agent's count is (ADR-0147 gives a count, the time of the oldest and opaque keys), so an agent's unread are taken as the newest
 *  `unreadMessages` of the held messages written to it since `unreadSinceMs`. A room counts the ones written to the room (a channel post or
 *  a person's post of its project), a conversation the direct ones between its two agents; a row that reached several agents counts once.
 *  Messages the window no longer holds are not counted. Keyed by `roomKey` and `talkKey`; a room or conversation with none is absent. */
export function chatUnread(fleet: UnreadFleet, messages: readonly MessageModel[]): { rooms: Map<string, number>; talks: Map<string, number> } {
  const unread = new Set<MessageModel>();
  for (const a of fleet) {
    const count = a.closed ? 0 : Math.floor(a.unreadMessages ?? 0);
    if (count <= 0) continue;
    const since = (a.unreadSinceMs ?? 0) - UNREAD_SKEW_MS;
    const mine = messages.filter((m) => messageFor(m, a.id) && m.atMs >= since).sort((x, y) => y.atMs - x.atMs);
    for (const m of mine.slice(0, count)) unread.add(m);
  }
  const rooms = new Map<string, number>();
  const talks = new Map<string, number>();
  const add = (map: Map<string, number>, key: string) => map.set(key, (map.get(key) ?? 0) + 1);
  for (const m of unread) {
    const pair = messageTalk(m);
    if (pair) { add(talks, talkKey(...pair)); continue; }
    const at = messageRoom(m, fleet);
    if (at !== undefined) add(rooms, ROOM + at);
  }
  return { rooms, talks };
}

/** What a chosen item shows: a room's messages and notices, a conversation's messages; an agent id (the unread chip's narrowing) the
 *  messages written to that agent; none chosen, everything. */
export function inChat(key: string | undefined, fleet: Fleet): { message: (m: MessageModel) => boolean; notice: (n: NoticeRowModel, project?: string) => boolean } {
  if (key?.startsWith(ROOM)) {
    const at = key.slice(ROOM.length);
    return { message: (m) => messageRoom(m, fleet) === at, notice: (n, project) => project !== undefined && n.project === project };
  }
  if (key?.startsWith(TALK)) {
    const [a, b] = key.slice(TALK.length).split('\n');
    return { message: (m) => { const p = messageTalk(m); return p !== undefined && p[0] === a && p[1] === b; }, notice: () => false };
  }
  if (key !== undefined) return { message: (m) => m.toId === key || (m.toIds?.includes(key) ?? false), notice: () => false };
  return { message: () => true, notice: () => true };
}
