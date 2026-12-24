// Team chat mailbox (t-5993; R4-4 t-4360): the second area lists what can be read (ADR-0024 Amendment C rule 2, t-11057): All messages
// first, then the rooms and the direct talks; Main renders the 2-pane message list + reading pane & composer (never a modal), with the
// filters (All · To me · From me · Needs a reply) as chips above the messages and Activity as one switch.
import { EmptyState } from '../components/EmptyState';
import { StateAvatar } from '../components/StateAvatar';
import { useContext, useEffect, useMemo } from 'react';
import { Everyone, EveryoneRoom } from '../components/EveryoneRoom';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { ListGroup, ListRow } from '../components/kit';
import { ChannelNotices, When } from '../components/TeamChat';
import { TeamChatMailbox, type ChatFilter } from '../components/TeamChatMailbox';
import { setChatFocus } from '../components/chatFocus';
import { teamUnread } from '../components/UnreadChip';
import { parseMailboxMessage } from '../components/chatMailboxParse';
import { chatRooms, chatUnread, inChat, roomKey, talkPair, type ChatRoom, type ChatTalk } from '../net/chatRooms';
import { visible } from '../net/hidden';
import { isOwnPost, useMineVersion } from '../net/teamChatPost';
import { HELD_MESSAGES, TEAM_CHANNEL, type MessageModel } from '../net/view';
import type { NoticeRowModel } from '../net/notices';
import type { PanelState } from '../layout/panels';
import { ALL_BOARDS, type Place, type PlaceProps } from './place';
import { SideHead } from './sideHead';

const LAST_KEY = 'agora.shell.chat.last';
let lastThisVisit: string | undefined;
function loadLast(): string | undefined {
  try { return localStorage.getItem(LAST_KEY) ?? undefined; } catch { return lastThisVisit; }
}
function saveLast(key: string) {
  lastThisVisit = key;
  try { localStorage.setItem(LAST_KEY, key); } catch { /* holds for this visit */ }
}

const unread = (s: PanelState) => teamUnread(s.fleet);
const held = (p: Pick<PlaceProps, 'state' | 'host'>) => p.host.heldMessages ?? p.state.messages;

const name = (fleet: PanelState['fleet'], id: string) => visible(fleet.find((a) => a.id === id)?.name ?? id);
const roomLabel = (r: ChatRoom) => t('team-chat-post-everyone', { project: visible(r.project) });
const talkLabel = (fleet: PanelState['fleet'], x: ChatTalk) => t('team-chat-between', { a: name(fleet, x.a), b: name(fleet, x.b) });

/** A channel's name as the window shows it: never with its hash (t-11057). */
export const channelName = (ch: string) => ch.replace(/^#/, '');

/** The project's own channels: an agent's `#project` and a person's post to everyone (`#team`, TEAM_CHANNEL). Their posts are already in
 *  their project's room, the one place called Everyone in that project (t-11057), so they are never listed apart. */
const ROOM_CHANNELS: readonly string[] = ['project', channelName(TEAM_CHANNEL)];

/** The other channels the messages were written to, by name. */
function channelsOf(messages: readonly MessageModel[]): string[] {
  const out = new Set<string>();
  for (const m of messages) {
    const ch = parseMailboxMessage(m).channel;
    if (ch && !ROOM_CHANNELS.includes(channelName(ch))) out.add(channelName(ch));
  }
  return [...out];
}

/** The filters the chips above the messages offer (t-11057). An old address of a filter folder (`#/chat/to-me`) is All messages with
 *  that chip on, and `#/chat/activity` is All messages with Show activity on: the words are reserved, no room or agent is keyed by them. */
const FILTER_ITEMS: readonly string[] = ['to-me', 'from-me', 'needs-reply'];
export function filterOfItem(item: string | undefined): { filter: ChatFilter; activity: boolean } {
  if (item !== undefined && FILTER_ITEMS.includes(item)) return { filter: item as ChatFilter, activity: false };
  return { filter: 'all', activity: item === 'activity' };
}

// The phone's folders screen (t-6063) marks no folder as the one open: it is the screen before any.
const NO_FOLDER = '\u0000';

function chosen(item: string | undefined, fleet: PanelState['fleet'], rooms: readonly ChatRoom[], talks: readonly ChatTalk[], channels: readonly string[]) {
  if (item === NO_FOLDER) return { folder: 'none' as const };
  if (!item || item === 'all' || item === 'activity' || FILTER_ITEMS.includes(item)) return { folder: 'all' as const };
  if (item.startsWith('chan:')) {
    const chan = channelName(item.slice(5));
    if (channels.includes(chan)) return { folder: 'channel' as const, chan };
  }
  const room = rooms.find((r) => r.key === item);
  if (room) return { folder: 'room' as const, room };
  const talk = talks.find((x) => x.key === item);
  if (talk) return { folder: 'talk' as const, talk };
  const agent = fleet.find((a) => a.id === item);
  if (agent) return { folder: 'agent' as const, agent };
  return { folder: 'all' as const };
}

export function chatLabel(s: PanelState, item: string): string | undefined {
  if (item === 'everyone') return t('everyone-room');
  if (item === 'to-me') return t('team-chat-folder-to-me');
  if (item === 'from-me') return t('team-chat-folder-from-me');
  if (item === 'needs-reply') return t('team-chat-folder-needs-reply');
  if (item === 'activity') return t('team-chat-folder-activity');
  if (item.startsWith('chan:')) return channelName(item.slice(5));
  const pair = talkPair(item);
  if (pair) return t('team-chat-between', { a: name(s.fleet, pair[0]), b: name(s.fleet, pair[1]) });
  const { rooms, talks } = chatRooms(s.fleet, s.messages);
  const c = chosen(item, s.fleet, rooms, talks, []);
  return c.room ? roomLabel(c.room) : c.talk ? talkLabel(s.fleet, c.talk) : c.agent ? visible(c.agent.name) : undefined;
}

// The mailbox's folders, rooms and direct threads (t-5993): the window's second area, and the phone's Team chat screen (t-6063).
export function ChatFolders({ fleet, messages, now, item, pick, marked = true, explainEmpty }: {
  fleet: PanelState['fleet']; messages: readonly MessageModel[]; now: number; item?: string; pick: (key?: string) => void;
  /** false: no row is marked as the open one (the phone's folders screen, t-6063). */
  marked?: boolean;
  explainEmpty?: boolean;
}) {
  const { rooms, talks } = useMemo(() => chatRooms(fleet, messages), [fleet, messages]);
  const unreadIn = useMemo(() => chatUnread(fleet, messages), [fleet, messages]);
  const channels = useMemo(() => channelsOf(messages), [messages]);
  const everyone = useContext(Everyone);
  const c = chosen(marked && item !== 'everyone' ? item : NO_FOLDER, fleet, rooms, talks, channels);
  // agent-272's read: All messages counts what is unread by the badge's own rule (`teamUnread`), so the window shows one number for it.
  const allUnread = teamUnread(fleet);
  // One line each (t-11057): the name, cut with an ellipsis (the whole name in its title); the unread count at the end, else the time under it.
  const when = (atMs: number | undefined) => (atMs ? <When atMs={atMs} now={now} className="" /> : undefined);
  const unreadMeta = (count: number) => (count > 0
    ? <span className="shell-meta" title={t('agent-unread', { count })}><span aria-hidden="true">{count}</span><span className="sr-only">{t('agent-unread', { count })}</span></span>
    : undefined);
  const named = (text: string, mark: 'room' | 'talk') => <span title={text} {...{ [`data-chat-${mark}`]: '' }}><b>{text}</b></span>;

  return (
    <div className="shell-list" data-chat-list="">
      <ListRow overview current={c.folder === 'all'} onClick={() => pick(undefined)} leading={<Icon name="chat" className="size-4 text-muted" />}
        label={t('team-chat-for-all')} meta={unreadMeta(allUnread)} />
      {everyone && <ListRow current={marked && item === 'everyone'} onClick={() => pick('everyone')}
        leading={<Icon name="globe" className="size-4 text-accent" />} label={t('everyone-room')} />}

      {explainEmpty && !everyone && !rooms.length && !channels.length && !talks.length && <EmptyState icon="chat" title={t('empty-messages-title')} hint={t('empty-messages-hint')} />}

      {c.agent && <ListRow current leading={<StateAvatar agent={c.agent} say />}
        label={t('team-chat-for', { name: visible(c.agent.name) })} sub={visible(c.agent.machine)} />}

      {(rooms.length > 0 || channels.length > 0) && <ListGroup label={t('team-chat-folder-rooms')} count={rooms.length + channels.length} />}
      {rooms.map((r) => {
        const count = unreadIn.rooms.get(r.key) ?? 0;
        return <ListRow key={r.key} current={c.room?.key === r.key} onClick={() => pick(r.key)} leading={<Icon name="chat" className="size-4 text-muted" />}
          label={named(roomLabel(r), 'room')} sub={count > 0 ? undefined : when(r.lastMs)} meta={unreadMeta(count)} />;
      })}
      {channels.map((ch) => (
        <ListRow key={`chan:${ch}`} current={c.folder === 'channel' && c.chan === ch} onClick={() => pick(`chan:${ch}`)}
          leading={<Icon name="chat" className="size-4 text-muted" />} label={<span title={ch}>{ch}</span>} />
      ))}

      {talks.length > 0 && <ListGroup label={t('team-chat-folder-direct')} count={talks.length} />}
      {talks.map((x) => {
        const count = unreadIn.talks.get(x.key) ?? 0;
        return <ListRow key={x.key} current={c.talk?.key === x.key} onClick={() => pick(x.key)} leading={<Icon name="chat" className="size-4 text-muted" />}
          label={named(talkLabel(fleet, x), 'talk')} sub={count > 0 ? undefined : when(x.lastMs)} meta={unreadMeta(count)} />;
      })}
    </div>
  );
}

function ChatSecond(p: PlaceProps) {
  const { state, nav } = p;
  const pick = (key?: string) => { setChatFocus(undefined); saveLast(key ?? ''); nav.go('chat', key); };
  return <>
    <SideHead labelKey="ide-tab-messages" />
    <ChatFolders fleet={state.fleet} messages={held(p)} now={state.now} item={nav.item} pick={pick} />
  </>;
}

/** Which kind of list is open, for its empty text (t-11057). */
export type ChatScope = 'all' | 'room' | 'talk' | 'agent' | 'channel';

/** What one room, thread, channel, agent or All messages shows (t-5993): its messages and notices, its title and facts, and the chip and
 *  switch an old filter address opens on (t-11057: the chips filter whatever is open). Shared by the window's Team chat and the phone's
 *  (t-6063). */
export function chatFolderView(item: string | undefined, fleet: PanelState['fleet'], messages: readonly MessageModel[], notices: readonly NoticeRowModel[]) {
  const { rooms, talks } = chatRooms(fleet, messages);
  const c = chosen(item, fleet, rooms, talks, channelsOf(messages));
  const { filter, activity } = filterOfItem(item);
  if (c.folder === 'channel' && c.chan) {
    const chan = c.chan;
    const shown = messages.filter((m) => { const ch = parseMailboxMessage(m).channel; return ch !== undefined && channelName(ch) === chan; });
    return { shown, shownNotices: [] as NoticeRowModel[], title: chan, facts: undefined as string | undefined, folderKey: `chan:${chan}`, machineTags: true,
      roomProjectId: undefined as string | undefined, hideComposer: false, filter, activity, scope: 'channel' as ChatScope };
  }
  const key = c.room ? c.room.key : c.talk ? c.talk.key : c.agent ? c.agent.id : undefined;
  const inside = inChat(key, fleet);
  const machinesOf = (ids: readonly string[]) => [...new Set(fleet.filter((a) => ids.includes(a.id)).map((a) => visible(a.machine)))];
  const roomMachines = c.room ? machinesOf(c.room.agents).length : 0;
  return {
    shown: messages.filter(inside.message),
    shownNotices: notices.filter((n) => inside.notice(n, c.room?.project)),
    title: c.room ? roomLabel(c.room) : c.talk ? talkLabel(fleet, c.talk) : c.agent ? t('team-chat-for', { name: visible(c.agent.name) }) : t('team-chat-for-all'),
    facts: c.room ? t('team-chat-room-facts', { agents: c.room.agents.length, machines: roomMachines })
      : c.talk ? machinesOf([c.talk.a, c.talk.b]).join(' · ') : undefined,
    folderKey: key ?? 'all',
    machineTags: !c.room || roomMachines > 1,
    roomProjectId: c.room?.projectId,
    hideComposer: c.folder === 'talk',
    filter,
    activity,
    scope: (c.room ? 'room' : c.talk ? 'talk' : c.agent ? 'agent' : 'all') as ChatScope,
  };
}

/** Where Team chat opens when nothing is chosen (t-11596): the person's own last choice while it still exists (`''` is All messages picked
 *  on purpose); else the room of the project the window is filtered to; else All messages. It never opens on an unread thread, so the
 *  composer is always there; an unread thread is a row with its count. Only a pick is saved (`saveLast`), never this default. */
export function chatOpensOn({ item, last, rooms, talks, projectId }: {
  item: string | undefined; last: string | undefined; rooms: readonly ChatRoom[]; talks: readonly ChatTalk[]; projectId: string | undefined;
}): string | undefined {
  if (item !== undefined) return undefined;
  if (last === '') return undefined;
  if (last !== undefined && (rooms.some((r) => r.key === last) || talks.some((x) => x.key === last))) return last;
  return projectId ? rooms.find((r) => r.key === roomKey(projectId))?.key : undefined;
}

function ChatMain(p: PlaceProps) {
  const { state, nav } = p;
  const messages = held(p);
  const notices = useContext(ChannelNotices);
  const { rooms, talks } = useMemo(() => chatRooms(state.fleet, messages), [state.fleet, messages]);
  const { item, go } = nav;
  const projectId = p.host.project?.id;
  const opensOn = useMemo(() => chatOpensOn({ item, last: loadLast(), rooms, talks, projectId }), [item, rooms, talks, projectId]);
  useEffect(() => { if (opensOn !== undefined) go('chat', opensOn, true); }, [opensOn, go]);

  const mineV = useMineVersion();
  const { shown, shownNotices, title, facts, folderKey, machineTags, roomProjectId, hideComposer, filter, activity, scope } = useMemo(
    () => chatFolderView(item, state.fleet, messages, notices), [item, state.fleet, messages, notices, mineV]); // eslint-disable-line react-hooks/exhaustive-deps

  const everyone = useContext(Everyone);
  if (item === 'everyone') return everyone ? <EveryoneRoom access={everyone} /> : <p className="p-3 text-muted">{t('everyone-unavailable')}</p>;
  return (
    <TeamChatMailbox
      messages={shown}
      notices={shownNotices}
      fleet={state.fleet}
      now={state.now}
      title={title}
      facts={facts}
      folderKey={folderKey}
      {...(roomProjectId ? { roomProjectId } : {})}
      machineTags={machineTags}
      hideComposer={hideComposer}
      filter={filter}
      activity={activity}
      scope={scope}
      {...(messages.length >= HELD_MESSAGES ? { oldest: HELD_MESSAGES } : {})}
      onOpenAgent={(id) => nav.go('agents', id)}
      onOpenBoard={() => nav.go('board')}
      onOpenChanges={() => nav.go('board', ALL_BOARDS, false, 'changes')}
    />
  );
}

export const chatPlace: Place = { id: 'chat', icon: 'chat', labelKey: 'ide-tab-messages', count: unread, itemLabel: chatLabel, Second: ChatSecond, Main: ChatMain };
