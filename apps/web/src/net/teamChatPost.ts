// t-3741: a person writes in a project's Team chat, to everyone in it or to one agent (`TeamChatPost`, docs/specs/protocol.md "A
// person's Team chat message"). Offered under `team_chat.post.v1`, which the hub gives the owner's and members' windows, never a
// viewer's. The hub takes the sender from the session; the window says only where and what. Pure but for the one access the window
// registers (`useRegisterTeamChatPost`) and the ids of the posts this window wrote (shown as "You").

import { useEffect, useSyncExternalStore } from 'react';
import type { agora } from '../gen/agora.js';
import { num } from './view';
import { t } from '../i18n';
import { refusalSentence, UNCERTAIN, type Outcome } from './errorText';

export const TEAM_CHAT_POST_CAPABILITY = 'team_chat.post.v1';
/** The most bytes the hub takes, after trimming (UTF-8). */
export const TEAM_CHAT_MAX_BYTES = 4096;

export interface Posted { messageId: string; delivered: number }

type Command = (node: string, body: { teamChatPost: agora.v1.TeamChatPost.$Properties }, idempotencyKey?: string) => Promise<agora.v1.CommandOk.$Properties>;

export interface TeamChatPostAccess {
  /** `toAgentId` empty is everyone in the project. `key` makes a retry of the same draft answer the first post. */
  post(projectId: string, toAgentId: string, body: string, key: string): Promise<Posted>;
}

export function teamChatPostAccess(command: Command): TeamChatPostAccess {
  return {
    async post(projectId, toAgentId, body, key) {
      const ok = await command('', { teamChatPost: { projectId, toAgentId, body } }, key);
      if (!ok.teamChatPosted) throw { code: 'protocol.invalid_message' };
      const posted = { messageId: ok.teamChatPosted.messageId ?? '', delivered: num(ok.teamChatPosted.deliveredTo) };
      markMine(posted.messageId);
      return posted;
    },
  };
}

export const TEAM_CHAT_OUTCOME: Outcome = { general: 'team-chat-post-failed', notDone: 'team-chat-post-not-sent', uncertain: 'team-chat-post-uncertain' };

/** The words of a refused post (t-13602): this window's own lost link, the table's words, else what happened and whether it was posted. */
export function postErrorWords(code: string, params: Readonly<Record<string, string>> = {}): string {
  // This window's own lost link: the draft keeps its key, and the hub keeps a post's key with the post for a day, through its restart
  // (crates/agora-hub/src/hub/team_chat.rs), so sending it again posts it once.
  if (code === 'node.offline' && !params.node_id) return t('team-chat-post-link-lost');
  const key = postErrorKey(code, params);
  return key === 'team-chat-post-failed' || UNCERTAIN.has(code) ? refusalSentence({ code, params }, TEAM_CHAT_OUTCOME) : t(key);
}

/** The UTF-8 length of what would be sent (the hub counts bytes after trimming). */
export const postBytes = (body: string): number => new TextEncoder().encode(body.trim()).length;

/** The locale key that says why a post was refused; a code this window does not know is said plainly. `node.offline` without a
 *  `node_id` is this window's own link, closed or lost before the answer (net/live.ts), not the agent's machine: the draft is kept with
 *  its key, so sending it again is the same post. */
export function postErrorKey(code: string, params: Readonly<Record<string, string>> = {}): string {
  if (code === 'node.offline' && !params.node_id) return 'team-chat-post-failed';
  switch (code) {
    case 'mesh.body_too_large': return 'team-chat-post-too-long';
    case 'mesh.recipient_unknown': return 'team-chat-post-gone';
    case 'node.offline': return 'team-chat-post-offline';
    case 'protocol.capability_missing': return 'team-chat-post-old-machine';
    case 'rate.limited': return 'team-chat-post-rate';
    case 'auth.forbidden': return 'team-chat-post-forbidden';
    default: return 'team-chat-post-failed';
  }
}

let current: TeamChatPostAccess | undefined;
const listeners = new Set<() => void>();
export function setTeamChatPostAccess(a: TeamChatPostAccess | undefined): void {
  // The ids are the hub's: another hub (the desktop app's next connection) starts again at `p-1`, so this window's own are forgotten;
  // also over a reconnect to the same hub, after which its posts show the person's name instead of "You".
  if (!a) clearMine();
  current = a;
  for (const l of [...listeners]) l();
}
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
export const useTeamChatPostAccess = (): TeamChatPostAccess | undefined => useSyncExternalStore(subscribe, () => current, () => current);

/** The app's one line: registers the access while the hub offers it to this window. */
export function useRegisterTeamChatPost(command: Command | undefined, offered: boolean): void {
  useEffect(() => {
    if (!command || !offered) return undefined;
    setTeamChatPostAccess(teamChatPostAccess(command));
    return () => setTeamChatPostAccess(undefined);
  }, [command, offered]);
}

// The posts this window wrote, by the hub's id, so their rows say "You", and (ADR-0106 Amendment A, t-6367) the person this window's
// connection is signed in as, from its `Welcome`: a post with that person id is theirs too, after a reload and in another window. An
// older hub names nobody, and then only the posts this window wrote are its own.
const mine = new Set<string>();
let me = '';
let mineVersion = 0;
const mineListeners = new Set<() => void>();
export function markMine(messageId: string): void {
  if (!messageId || mine.has(messageId)) return;
  mine.add(messageId);
  mineVersion++;
  for (const l of [...mineListeners]) l();
}
/** Who this window's connection is signed in as (`Welcome.person_id`; empty: an older hub, or no connection). */
export function setMyPersonId(personId: string): void {
  if (personId === me) return;
  me = personId;
  mineVersion++;
  for (const l of [...mineListeners]) l();
}
function clearMine(): void {
  if (mine.size === 0) return;
  mine.clear();
  mineVersion++;
  for (const l of [...mineListeners]) l();
}
export const isMine = (messageId: string | undefined): boolean => !!messageId && mine.has(messageId);
/** A person's Team chat post is this person's own: this window wrote it, or the hub names this window's person as its sender. */
export const isOwnPost = (person: { messageId: string; personId: string } | undefined): boolean =>
  !!person && (isMine(person.messageId) || (me !== '' && person.personId === me));
const subscribeMine = (l: () => void) => { mineListeners.add(l); return () => { mineListeners.delete(l); }; };
/** Re-renders when this window writes a post; read `isMine` after it. */
export const useMineVersion = (): number => useSyncExternalStore(subscribeMine, () => mineVersion, () => mineVersion);
