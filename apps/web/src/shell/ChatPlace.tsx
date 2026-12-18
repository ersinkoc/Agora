// Team chat mailbox (t-5993; R4-4 t-4360): left second area holds mailbox folders (All, To me, From me, Needs a reply,
// Activity, Channels, Direct), while Main renders the 2-pane message list + reading pane & composer (never a modal).
import { useContext, useEffect, useMemo } from 'react';
import { Everyone, EveryoneRoom } from '../components/EveryoneRoom';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { AgentAvatar, ListRow } from '../components/kit';
import { ChannelNotices, When } from '../components/TeamChat';
import { TeamChatMailbox } from '../components/TeamChatMailbox';
import { setChatFocus } from '../components/chatFocus';
import { teamUnread } from '../components/UnreadChip';
import { parseMailboxMessage } from '../components/chatMailboxParse';
import { chatRooms, chatUnread, inChat, talkPair, type ChatRoom, type ChatTalk } from '../net/chatRooms';
import { agentKindOf } from '../net/fleet';
import { visible } from '../net/hidden';
import { isOwnPost, useMineVersion } from '../net/teamChatPost';
import type { MessageModel } from '../net/view';
import type { NoticeRowModel } from '../net/notices';
import type { PanelState } from '../layout/panels';
import type { Place, PlaceProps } from './place';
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

function channelsOf(messages: readonly MessageModel[]): string[] {
  const out = new Set<string>();
  for (const m of messages) {
    const ch = parseMailboxMessage(m).channel;
    if (ch) out.add(ch);
  }
  return [...out];
}

// The phone's folders screen (t-6063) marks no folder as the one open: it is the screen before any.
const NO_FOLDER = '\u0000';

function chosen(item: string | undefined, fleet: PanelState['fleet'], rooms: readonly ChatRoom[], talks: readonly ChatTalk[], channels: readonly string[]) {
  if (item === NO_FOLDER) return { folder: 'none' as const };
  if (!item || item === 'all') return { folder: 'all' as const };
  if (item === 'to-me' || item === 'from-me' || item === 'needs-reply' || item === 'activity') return { folder: item };
  if (item.startsWith('chan:')) {
    const chan = item.slice(5);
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
  if (item.startsWith('chan:')) return item.slice(5);
  const pair = talkPair(item);
  if (pair) return t('team-chat-between', { a: name(s.fleet, pair[0]), b: name(s.fleet, pair[1]) });
  const { rooms, talks } = chatRooms(s.fleet, s.messages);
  const c = chosen(item, s.fleet, rooms, talks, []);
  return c.room ? roomLabel(c.room) : c.talk ? talkLabel(s.fleet, c.talk) : c.agent ? visible(c.agent.name) : undefined;
}

// The mailbox's folders, rooms and direct threads (t-5993): the window's second area, and the phone's Team chat screen (t-6063).
export function ChatFolders({ fleet, messages, now, item, pick, marked = true }: {
  fleet: PanelState['fleet']; messages: readonly MessageModel[]; now: number; item?: string; pick: (key?: string) => void;
  /** false: no row is marked as the open one (the phone's folders screen, t-6063). */
  marked?: boolean;
}) {
  const { rooms, talks } = useMemo(() => chatRooms(fleet, messages), [fleet, messages]);
  const unreadIn = useMemo(() => chatUnread(fleet, messages), [fleet, messages]);
  const channels = useMemo(() => channelsOf(messages), [messages]);
  const everyone = useContext(Everyone);
  const c = chosen(marked && item !== 'everyone' ? item : NO_FOLDER, fleet, rooms, talks, channels);
  // t-6367: which posts are the person's own changes when this window writes one or learns who it is.
  const mineV = useMineVersion();

  const counts = useMemo(() => {
    let all = 0; let toMe = 0; let fromMe = 0; let needsReply = 0; let activity = 0;
    for (const m of messages) {
      const pm = parseMailboxMessage(m);
      if (pm.isActivity) { activity++; continue; }
      all++;
      if (isOwnPost(m.person)) fromMe++;
      else toMe++;
      if (pm.needsReply) needsReply++;
    }
    return { all, toMe, fromMe, needsReply, activity };
  }, [messages, mineV]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className="shell-list">
      {everyone && <ListRow current={marked && item === 'everyone'} onClick={() => pick('everyone')}
        leading={<Icon name="globe" className="size-4 text-accent" />} label={t('everyone-room')} />}
      <ListRow current={c.folder === 'all'} onClick={() => pick(undefined)} leading={<Icon name="chat" className="size-4 text-muted" />} label={t('team-chat-for-all')} meta={<span className="shell-meta">{counts.all}</span>} />
      <ListRow current={c.folder === 'to-me'} onClick={() => pick('to-me')} leading={<Icon name="download" className="size-4 text-muted" />} label={t('team-chat-folder-to-me')} meta={<span className="shell-meta">{counts.toMe}</span>} />
      <ListRow current={c.folder === 'from-me'} onClick={() => pick('from-me')} leading={<Icon name="arrowUp" className="size-4 text-muted" />} label={t('team-chat-folder-from-me')} meta={<span className="shell-meta">{counts.fromMe}</span>} />
      <ListRow current={c.folder === 'needs-reply'} onClick={() => pick('needs-reply')} leading={<Icon name="bell" className="size-4 text-muted" />} label={t('team-chat-folder-needs-reply')} meta={counts.needsReply > 0 ? <span className="shell-meta">{counts.needsReply}</span> : undefined} />
      <ListRow current={c.folder === 'activity'} onClick={() => pick('activity')} leading={<Icon name="gauge" className="size-4 text-muted" />} label={t('team-chat-folder-activity')} meta={<span className="shell-meta">{counts.activity}</span>} />

      {c.agent && <ListRow current leading={<AgentAvatar accent={c.agent.accent} kind={agentKindOf(c.agent)} size="s" />}
        label={<span className="shell-two"><b>{t('team-chat-for', { name: visible(c.agent.name) })}</b><span>{visible(c.agent.machine)}</span></span>} />}

      {(channels.length > 0 || rooms.length > 0) && <div className="shell-group-label">{t('team-chat-folder-channels')}</div>}
      {channels.map((ch) => (
        <ListRow key={`chan:${ch}`} current={c.folder === 'channel' && c.chan === ch} onClick={() => pick(`chan:${ch}`)}
          leading={<Icon name="chat" className="size-4 text-muted" />} label={ch} />
      ))}
      {rooms.map((r) => {
        const count = unreadIn.rooms.get(r.key) ?? 0;
        return <ListRow key={r.key} current={c.room?.key === r.key} onClick={() => pick(r.key)} leading={<Icon name="chat" className="size-4 text-muted" />}
          label={<span className="shell-two" data-chat-room><b>{roomLabel(r)}</b>{count > 0 ? <span>{t('agent-unread', { count })}</span> : r.lastMs ? <span><When atMs={r.lastMs} now={now} className="" /></span> : null}</span>} />;
      })}

      {talks.length > 0 && <div className="shell-group-label">{t('team-chat-folder-direct')}</div>}
      {talks.map((x) => {
        const count = unreadIn.talks.get(x.key) ?? 0;
        return <ListRow key={x.key} current={c.talk?.key === x.key} onClick={() => pick(x.key)} leading={<Icon name="chat" className="size-4 text-muted" />}
          label={<span className="shell-two" data-chat-talk><b>{talkLabel(fleet, x)}</b>{count > 0 ? <span>{t('agent-unread', { count })}</span> : <span><When atMs={x.lastMs} now={now} className="" /></span>}</span>} />;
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

/** What one folder, room, thread or agent shows (t-5993): its messages and notices, its title and facts. Shared by the window's Team
 * chat and the phone's (t-6063). */
export function chatFolderView(item: string | undefined, fleet: PanelState['fleet'], messages: readonly MessageModel[], notices: readonly NoticeRowModel[]) {
  const { rooms, talks } = chatRooms(fleet, messages);
  const c = chosen(item, fleet, rooms, talks, channelsOf(messages));
  // t-6613: To me also lists a flow's message, which is addressed to the person; an accepted task's notice stays in All messages and the room.
  const folder = (shown: MessageModel[], title: string, folderKey: string) => ({ shown, shownNotices: folderKey === 'to-me' ? notices.filter((n) => !!n.flow) : [], title, facts: undefined as string | undefined, folderKey, machineTags: true, roomProjectId: undefined as string | undefined, hideComposer: false });
  if (c.folder === 'to-me') return folder(messages.filter((m) => !isOwnPost(m.person) && !parseMailboxMessage(m).isActivity), t('team-chat-folder-to-me'), 'to-me');
  if (c.folder === 'from-me') return folder(messages.filter((m) => isOwnPost(m.person)), t('team-chat-folder-from-me'), 'from-me');
  if (c.folder === 'needs-reply') return folder(messages.filter((m) => parseMailboxMessage(m).needsReply), t('team-chat-folder-needs-reply'), 'needs-reply');
  if (c.folder === 'activity') return folder(messages.filter((m) => parseMailboxMessage(m).isActivity), t('team-chat-folder-activity'), 'activity');
  if (c.folder === 'channel' && c.chan) return folder(messages.filter((m) => parseMailboxMessage(m).channel === c.chan), c.chan, `chan:${c.chan}`);
  const key = c.room ? c.room.key : c.talk ? c.talk.key : c.agent ? c.agent.id : undefined;
  const filter = inChat(key, fleet);
  const machinesOf = (ids: readonly string[]) => [...new Set(fleet.filter((a) => ids.includes(a.id)).map((a) => visible(a.machine)))];
  const roomMachines = c.room ? machinesOf(c.room.agents).length : 0;
  return {
    shown: messages.filter(filter.message),
    shownNotices: notices.filter((n) => filter.notice(n, c.room?.project)),
    title: c.room ? roomLabel(c.room) : c.talk ? talkLabel(fleet, c.talk) : c.agent ? t('team-chat-for', { name: visible(c.agent.name) }) : t('team-chat-for-all'),
    facts: c.room ? t('team-chat-room-facts', { agents: c.room.agents.length, machines: roomMachines })
      : c.talk ? machinesOf([c.talk.a, c.talk.b]).join(' · ') : undefined,
    folderKey: key ?? 'all',
    machineTags: !c.room || roomMachines > 1,
    roomProjectId: c.room?.projectId,
    hideComposer: c.folder === 'talk',
  };
}

function ChatMain(p: PlaceProps) {
  const { state, nav } = p;
  const messages = held(p);
  const notices = useContext(ChannelNotices);
  const { rooms, talks } = useMemo(() => chatRooms(state.fleet, messages), [state.fleet, messages]);
  const { item, go } = nav;
  const opensOn = useMemo(() => {
    if (item !== undefined) return undefined;
    const last = loadLast();
    if (last !== undefined) return last !== '' && (rooms.some((r) => r.key === last) || talks.some((x) => x.key === last)) ? last : undefined;
    const unreadIn = chatUnread(state.fleet, messages);
    return rooms.find((r) => (unreadIn.rooms.get(r.key) ?? 0) > 0)?.key ?? talks.find((x) => (unreadIn.talks.get(x.key) ?? 0) > 0)?.key;
  }, [item, rooms, talks, state.fleet, messages]);
  useEffect(() => { if (opensOn !== undefined) go('chat', opensOn); }, [opensOn, go]);

  const mineV = useMineVersion();
  const { shown, shownNotices, title, facts, folderKey, machineTags, roomProjectId, hideComposer } = useMemo(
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
      onOpenAgent={(id) => nav.go('agents', id)}
      onOpenBoard={() => nav.go('board')}
      onOpenChanges={() => nav.go('changes')}
    />
  );
}

export const chatPlace: Place = { id: 'chat', icon: 'chat', labelKey: 'ide-tab-messages', count: unread, itemLabel: chatLabel, Second: ChatSecond, Main: ChatMain };
