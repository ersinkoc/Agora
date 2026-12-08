// Team chat (t-4360, R4-4; the t-3703 frame `chat`): the second area lists All messages, then the rooms (a project's Everyone, the same
// target the composer offers) with how many messages their agents have not read, then the conversations (what two agents wrote to each
// other alone) with when the last one came. The main area shows the chosen one's messages. The place sees every message the window holds
// (`host.heldMessages`, at most 50), where the right sidebar's tab shows the 5 newest. An agent chosen through its unread chip (chatFocus,
// ADR-0147 Amendment A point 5) stays a choice of its own, the messages written to it.
import { useContext, useEffect, useMemo } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { AgentAvatar, ListRow } from '../components/kit';
import { EmptyState } from '../components/EmptyState';
import { ChannelNotices, TeamChat } from '../components/TeamChat';
import { TeamChatComposer } from '../components/TeamChatComposer';
import { setChatFocus } from '../components/chatFocus';
import { teamUnread } from '../components/UnreadChip';
import { chatRooms, inChat, talkPair, type ChatRoom, type ChatTalk } from '../net/chatRooms';
import { agentKindOf } from '../net/fleet';
import { visible } from '../net/hidden';
import { ago } from '../net/time';
import type { PanelState } from '../layout/panels';
import type { Place, PlaceProps } from './place';
import { SideHead } from './sideHead';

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
  const c = chosen(nav.item, state.fleet, rooms, talks);
  const pick = (key?: string) => { setChatFocus(undefined); nav.go('chat', key); };
  return <>
    <SideHead labelKey="ide-tab-messages" />
    <div className="shell-list">
      <ListRow current={!c} onClick={() => pick(undefined)} leading={<Icon name="chat" className="size-4 text-muted" />} label={t('team-chat-for-all')} meta={<span className="shell-meta">{messages.length}</span>} />
      {c?.agent && <ListRow current leading={<AgentAvatar accent={c.agent.accent} kind={agentKindOf(c.agent)} size="s" />}
        label={<span className="shell-two"><b>{t('team-chat-for', { name: visible(c.agent.name) })}</b><span>{visible(c.agent.machine)}</span></span>} />}
      {rooms.map((r) => {
        const count = teamUnread(state.fleet.filter((a) => r.agents.includes(a.id)));
        return <ListRow key={r.key} current={c?.room?.key === r.key} onClick={() => pick(r.key)} leading={<Icon name="chat" className="size-4 text-muted" />}
          label={<span className="shell-two" data-chat-room><b>{roomLabel(r)}</b>{count > 0 ? <span>{t('agent-unread', { count })}</span> : r.lastMs ? <span>{ago(r.lastMs, state.now)}</span> : null}</span>} />;
      })}
      {talks.map((x) => <ListRow key={x.key} current={c?.talk?.key === x.key} onClick={() => pick(x.key)} leading={<Icon name="chat" className="size-4 text-muted" />}
        label={<span className="shell-two" data-chat-talk><b>{talkLabel(state.fleet, x)}</b><span>{ago(x.lastMs, state.now)}</span></span>} />)}
      {/* t-4126: nothing held and nothing unread: the calm line under the rooms, which stay (the composer can still write to them). */}
      {messages.length === 0 && unread(state) === 0 && <div className="shell-calm" role="status"><p>{t('empty-messages-title')}</p><p>{t('empty-messages-hint')}</p></div>}
    </div>
  </>;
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
  const filter = inChat(c ? item : undefined, state.fleet);
  const shown = messages.filter(filter.message);
  const shownNotices = notices.filter((n) => filter.notice(n, c?.room?.project));
  return <div className="shell-scroll"><div className="p-4">
    {shown.length === 0 && shownNotices.length === 0
      ? <EmptyState icon="chat" title={t('empty-messages-title')} hint={t('empty-messages-hint')} />
      : <TeamChat messages={shown} notices={shownNotices} fleet={state.fleet} now={state.now} />}
    {/* Until its To follows the room (t-4360 slice b), the composer is not under a room or a conversation: its own default, the first
        project's Everyone, could send there to another project than the one shown. */}
    {!c?.room && !c?.talk && <TeamChatComposer fleet={state.fleet} />}
  </div></div>;
}

export const chatPlace: Place = { id: 'chat', icon: 'chat', labelKey: 'ide-tab-messages', count: unread, itemLabel: chatLabel, Second: ChatSecond, Main: ChatMain };
