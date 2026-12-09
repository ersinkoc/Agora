// Team chat (t-4360, R4-4; the t-3703 frame `chat`): the second area lists All messages, then the rooms (a project's Everyone, the same
// target the composer offers) with how many of the messages written to the room are unread, then the conversations (what two agents wrote
// to each other alone) with their unread, else when the last one came (t-4476: `chatUnread`). The main area shows the chosen one's messages. The place sees every message the window holds
// (`host.heldMessages`, at most 50), where the right sidebar's tab shows the 5 newest. An agent chosen through its unread chip (chatFocus,
// ADR-0147 Amendment A point 5) stays a choice of its own, the messages written to it.
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { AgentAvatar, ListRow } from '../components/kit';
import { EmptyState } from '../components/EmptyState';
import { ChannelNotices, TeamChat, When } from '../components/TeamChat';
import { TeamChatComposer } from '../components/TeamChatComposer';
import { setChatFocus } from '../components/chatFocus';
import { teamUnread } from '../components/UnreadChip';
import { chatRooms, chatUnread, inChat, talkPair, type ChatRoom, type ChatTalk } from '../net/chatRooms';
import { agentKindOf } from '../net/fleet';
import { visible } from '../net/hidden';
import { atBottom, grew, jumped, scrolled, start, type Follow } from '../net/follow';
import type { PanelState } from '../layout/panels';
import type { Place, PlaceProps } from './place';
import { SideHead } from './sideHead';

// t-4421 (the round 4 close audit's gap 6): what was chosen last here (a room's or a conversation's key, '' for All messages), so the
// place opens on it; never chosen, on the first room with unread messages. Storage may be blocked: then the choice holds for this visit.
const LAST_KEY = 'agora.shell.chat.last';
let lastThisVisit: string | undefined;
function loadLast(): string | undefined {
  try { return localStorage.getItem(LAST_KEY) ?? undefined; } catch { return lastThisVisit; }
}
function saveLast(key: string) {
  lastThisVisit = key;
  try { localStorage.setItem(LAST_KEY, key); } catch { /* holds for this visit */ }
}

// ADR-0147 Amendment B: one post that reached several agents counts once (the badge and the status bar).
const unread = (s: PanelState) => teamUnread(s.fleet);
const held = (p: Pick<PlaceProps, 'state' | 'host'>) => p.host.heldMessages ?? p.state.messages;

const name = (fleet: PanelState['fleet'], id: string) => visible(fleet.find((a) => a.id === id)?.name ?? id);
const roomLabel = (r: ChatRoom) => t('team-chat-post-everyone', { project: visible(r.project) });
const talkLabel = (fleet: PanelState['fleet'], x: ChatTalk) => t('team-chat-between', { a: name(fleet, x.a), b: name(fleet, x.b) });

/** What the place's item is: a room, a conversation, an agent the unread chip chose, or nothing this window knows (undefined). */
function chosen(item: string | undefined, fleet: PanelState['fleet'], rooms: readonly ChatRoom[], talks: readonly ChatTalk[]) {
  if (item === undefined) return undefined;
  const room = rooms.find((r) => r.key === item);
  if (room) return { room };
  const talk = talks.find((x) => x.key === item);
  if (talk) return { talk };
  const agent = fleet.find((a) => a.id === item);
  return agent ? { agent } : undefined;
}

/** The breadcrumb's last part: the room, the conversation or the agent. */
export function chatLabel(s: PanelState, item: string): string | undefined {
  // A conversation is named by its key (the crumb sees only the sidebar's 5 newest messages, which may not hold it any more).
  const pair = talkPair(item);
  if (pair) return t('team-chat-between', { a: name(s.fleet, pair[0]), b: name(s.fleet, pair[1]) });
  const { rooms, talks } = chatRooms(s.fleet, s.messages);
  const c = chosen(item, s.fleet, rooms, talks);
  return c?.room ? roomLabel(c.room) : c?.talk ? talkLabel(s.fleet, c.talk) : c?.agent ? visible(c.agent.name) : undefined;
}

function ChatSecond(p: PlaceProps) {
  const { state, nav } = p;
  const messages = held(p);
  const { rooms, talks } = useMemo(() => chatRooms(state.fleet, messages), [state.fleet, messages]);
  const unreadIn = useMemo(() => chatUnread(state.fleet, messages), [state.fleet, messages]);
  const c = chosen(nav.item, state.fleet, rooms, talks);
  const pick = (key?: string) => { setChatFocus(undefined); saveLast(key ?? ''); nav.go('chat', key); };
  return <>
    <SideHead labelKey="ide-tab-messages" />
    <div className="shell-list">
      <ListRow current={!c} onClick={() => pick(undefined)} leading={<Icon name="chat" className="size-4 text-muted" />} label={t('team-chat-for-all')} meta={<span className="shell-meta">{messages.length}</span>} />
      {c?.agent && <ListRow current leading={<AgentAvatar accent={c.agent.accent} kind={agentKindOf(c.agent)} size="s" />}
        label={<span className="shell-two"><b>{t('team-chat-for', { name: visible(c.agent.name) })}</b><span>{visible(c.agent.machine)}</span></span>} />}
      {rooms.map((r) => {
        // t-4476: the room's own unread (its channel and person posts), never its agents' direct messages, which are a conversation's.
        const count = unreadIn.rooms.get(r.key) ?? 0;
        return <ListRow key={r.key} current={c?.room?.key === r.key} onClick={() => pick(r.key)} leading={<Icon name="chat" className="size-4 text-muted" />}
          label={<span className="shell-two" data-chat-room><b>{roomLabel(r)}</b>{count > 0 ? <span>{t('agent-unread', { count })}</span> : r.lastMs ? <span><When atMs={r.lastMs} now={state.now} className="" /></span> : <span>{t('team-chat-room-empty')}</span>}</span>} />;
      })}
      {talks.map((x) => {
        const count = unreadIn.talks.get(x.key) ?? 0;
        return <ListRow key={x.key} current={c?.talk?.key === x.key} onClick={() => pick(x.key)} leading={<Icon name="chat" className="size-4 text-muted" />}
          label={<span className="shell-two" data-chat-talk><b>{talkLabel(state.fleet, x)}</b>{count > 0 ? <span>{t('agent-unread', { count })}</span> : <span><When atMs={x.lastMs} now={state.now} className="" /></span>}</span>} />;
      })}
      {/* t-4126: nothing held and nothing unread: the calm line under the rooms, which stay (the composer can still write to them). */}
      {messages.length === 0 && unread(state) === 0 && <div className="shell-calm" role="status"><p>{t('empty-messages-title')}</p><p>{t('empty-messages-hint')}</p></div>}
    </div>
  </>;
}

// The framed list follows its newest message only while the reader is at its end (net/follow.ts, as an agent's conversation does); once
// they scroll up nothing moves under them and "Jump to latest" counts what came.
function useFollowEnd(count: number) {
  const log = useRef<HTMLDivElement>(null);
  const [follow, setFollow] = useState<Follow>(start);
  const following = useRef(true);
  const seen = useRef(count);
  const pin = () => { const el = log.current; if (el) el.scrollTop = el.scrollHeight; };
  useLayoutEffect(() => {
    const added = count - seen.current;
    seen.current = count;
    if (following.current) pin(); else if (added > 0) setFollow((f) => grew(f, added));
  }, [count]);
  const onScroll = () => { const el = log.current; if (!el) return; const bottom = atBottom(el); following.current = bottom; setFollow((f) => scrolled(f, bottom)); };
  const toLatest = () => { following.current = true; pin(); setFollow(jumped()); };
  return { log, follow, onScroll, toLatest };
}

function ChatMain(p: PlaceProps) {
  const { state, nav } = p;
  const messages = held(p);
  const notices = useContext(ChannelNotices);
  const { rooms, talks } = useMemo(() => chatRooms(state.fleet, messages), [state.fleet, messages]);
  const c = chosen(nav.item, state.fleet, rooms, talks);
  // A room or conversation this window no longer knows (a reload, an agent gone): All messages, as the second area shows it.
  const { item, go } = nav;
  useEffect(() => { if (item !== undefined && !c) go('chat'); }, [item, c, go]);
  // Opened with nothing chosen: the room or conversation chosen last once this window knows it (until then, All messages), else the
  // first room with unread messages of its own, else the first conversation with some (t-4476); All messages chosen by hand stays.
  const opensOn = useMemo(() => {
    if (item !== undefined) return undefined;
    const last = loadLast();
    if (last !== undefined) return last !== '' && (rooms.some((r) => r.key === last) || talks.some((x) => x.key === last)) ? last : undefined;
    const unreadIn = chatUnread(state.fleet, messages);
    return rooms.find((r) => (unreadIn.rooms.get(r.key) ?? 0) > 0)?.key ?? talks.find((x) => (unreadIn.talks.get(x.key) ?? 0) > 0)?.key;
  }, [item, rooms, talks, state.fleet, messages]);
  useEffect(() => { if (opensOn !== undefined) go('chat', opensOn); }, [opensOn, go]);
  const filter = inChat(c ? item : undefined, state.fleet);
  const shown = messages.filter(filter.message);
  const shownNotices = notices.filter((n) => filter.notice(n, c?.room?.project));
  const { log, follow, onScroll, toLatest } = useFollowEnd(shown.length + shownNotices.length);
  // The head: what is shown and who is in it (the frame's "Everyone · shop-api  5 agents …").
  const title = c?.room ? roomLabel(c.room) : c?.talk ? talkLabel(state.fleet, c.talk) : c?.agent ? t('team-chat-for', { name: visible(c.agent.name) }) : t('team-chat-for-all');
  const machinesOf = (ids: readonly string[]) => [...new Set(state.fleet.filter((a) => ids.includes(a.id)).map((a) => visible(a.machine)))];
  const roomMachines = c?.room ? machinesOf(c.room.agents).length : 0;
  const facts = c?.room ? t('team-chat-room-facts', { agents: c.room.agents.length, machines: roomMachines })
    : c?.talk ? machinesOf([c.talk.a, c.talk.b]).join(' · ') : undefined;
  const empty = shown.length === 0 && shownNotices.length === 0;
  return <div className="chat-place">
    <header className="chat-place__head"><h2>{title}</h2>{facts && <span>{facts}</span>}</header>
    <div className="chat-place__body">
    <div className="chat-place__log" ref={log} onScroll={onScroll}>
      {empty
        ? <EmptyState icon="chat" title={t('empty-messages-title')} hint={t('empty-messages-hint')} />
        : <div className="chat-place__frame"><TeamChat messages={shown} notices={shownNotices} fleet={state.fleet} now={state.now} oldestFirst machineTags={!c?.room || roomMachines > 1} /></div>}
    </div>
    {!follow.following && !empty && <button type="button" className="terminal-jump chat-place__jump" onClick={toLatest}>
      <Icon name="chevronDown" className="size-3.5" />{follow.unseen > 0 ? t('chat-jump-new', { count: follow.unseen }) : t('chat-jump')}
    </button>}
    </div>
    {/* Pinned under the list. A room's composer writes to its Everyone (never another project's); a conversation is two agents', so it
        has none. */}
    {!c?.talk && <div className="chat-place__compose"><TeamChatComposer fleet={state.fleet} {...(c?.room ? { room: { projectId: c.room.projectId } } : {})} /></div>}
  </div>;
}

export const chatPlace: Place = { id: 'chat', icon: 'chat', labelKey: 'ide-tab-messages', count: unread, itemLabel: chatLabel, Second: ChatSecond, Main: ChatMain };
