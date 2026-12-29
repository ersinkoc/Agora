import { copyOrSay } from '../net/copyRefused';
import { TaskRefText } from './TaskRef';
import * as Dialog from '@radix-ui/react-dialog';
import { createContext, useContext, useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { contextMenu } from '../layout/ContextMenu';
import { AgentMenuContext } from './agentMenu';
import { getLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { agoWords } from '../net/time';
import type { NoticeRowModel } from '../net/notices';
import { messageFor, TEAM_CHANNEL, type MessageModel } from '../net/view';
import { setChatFocus, useChatFocus } from './chatFocus';
import { OWNER_MAX, plain, TITLE_MAX, plainProse } from './boardColumns';
import { Icon } from './Icon';
import { kindOf } from './AgentTile';
import { AgentAvatar, RoleBadge, Tag } from './kit';
import { StateAvatar } from './StateAvatar';
import { useAgentRoles } from './useAgentRole';
import { onFontsLoaded } from '../design/fontsLoaded';
import { isOwnPost, useMineVersion } from '../net/teamChatPost';

// The team chat (the mesh, in the UI's words): what agents wrote to each other, newest first. Each row is the sender's avatar, who wrote to
// whom, how long ago, and the text cut to two lines; the row opens the whole text in a reading view (Esc closes it). Agent text is untrusted
// data (threat model): it is drawn only as text, never as HTML or markdown, a link in it is not made clickable, and control and bidirectional
// characters are removed from it and from the names (as on the board).
// ADR-0130: `notices` are the hub's own rows in a project's channel, one per accepted task (the task's title from the board, the project,
// the time; never who gave or accepted it). They sit among the messages by time and open nothing; they wake nobody (nothing that watches
// new messages sees them).
// ADR-0147 Amendment A point 5 (t-2314): after a click on an agent's unread chip it shows only the messages written to that agent (to it
// alone, or a channel post that reached it; no notices), under a line that names the agent and shows all again.
// t-3741: a person's post (from a window's composer, `TeamChatComposer`) is a row too, from the person ("You" for this window's own),
// marked as a person's, and marked when no agent got it.
// t-4360: `oldestFirst` (the Team chat place's framed list, which reads down to the composer under it) draws the same rows oldest first.
// t-4421: `machineTags` false (a room whose agents all work on one machine) leaves out the tag naming the machine a message went to;
// the whole message (its reader) still says it.
export function TeamChat({ messages: all, notices: allNotices = [], fleet = [], now, oldestFirst = false, machineTags = true }: { messages: readonly MessageModel[]; notices?: readonly NoticeRowModel[]; fleet?: readonly AgentTileModel[]; now: number; oldestFirst?: boolean; machineTags?: boolean }) {
  const focus = useChatFocus();
  // t-3741: a post this window just wrote says "You" once the hub answered.
  useMineVersion();
  const messages = focus === undefined ? all : all.filter((m) => messageFor(m, focus));
  const notices = focus === undefined ? allNotices : [];
  const focusName = focus === undefined ? undefined : visible(fleet.find((a) => a.id === focus)?.name ?? focus);
  const [reading, setReading] = useState<MessageModel>();
  // The row the view was opened from gets focus back when it closes (a dialog with no Radix trigger would otherwise drop it on the page);
  // if newer messages replaced that row meanwhile, the newest row does.
  const opener = useRef<HTMLElement | null>(null);
  const sender = (m: MessageModel) => (m.fromId === undefined ? undefined : fleet.find((a) => a.id === m.fromId));
  return <>
    {focusName !== undefined && <div className="mb-2 flex flex-wrap items-center gap-2 text-xs text-muted" data-chat-focus={focus}>
      <span className="min-w-0 flex-1 truncate font-medium text-ink" role="status">{t('team-chat-for', { name: focusName })}</span>
      <button type="button" className="kit-btn kit-btn--sm" onClick={() => setChatFocus(undefined)}>{t('team-chat-for-all')}</button>
    </div>}
    {focusName !== undefined && messages.length === 0 && <p className="m-0 text-xs text-muted">{t('team-chat-for-none', { name: focusName })}</p>}
    <ul className="m-0 grid list-none gap-0.5 p-0" aria-label={focusName === undefined ? t('ide-tab-messages') : t('team-chat-for', { name: focusName })}>
      {(oldestFirst ? merged(messages, notices).reverse() : merged(messages, notices)).map((r) => r.notice
        ? <li key={`notice-${r.notice.id}`}><NoticeRow n={r.notice} now={now} /></li>
        : <li key={`${r.m.atMs}-${r.at}`}><MessageRow m={r.m} agent={sender(r.m)} now={now} machineTags={machineTags} onOpen={(row) => { opener.current = row; setReading(r.m); }} /></li>)}
    </ul>
    {reading && <MessageReader m={reading} agent={sender(reading)} now={now} onClose={() => setReading(undefined)} returnTo={opener} />}
  </>;
}

/** The owner's channel notices (ADR-0130), given by the window to every Team chat it draws (the side panel, a layout panel, the phone). */
export const ChannelNotices = createContext<readonly NoticeRowModel[]>([]);

// `at` is a message's index in `messages`, so its row keeps its key when a notice is placed above it.
type Row = { notice: NoticeRowModel; m?: undefined } | { notice?: undefined; m: MessageModel; at: number };

/** Both lists newest first, as one: a notice goes before a message of the same time. */
export function merged(messages: readonly MessageModel[], notices: readonly NoticeRowModel[]): Row[] {
  const out: Row[] = [];
  let i = 0;
  let j = 0;
  while (i < messages.length || j < notices.length) {
    const m = messages[i];
    const n = notices[j];
    if (n && (!m || n.atMs >= m.atMs)) { out.push({ notice: n }); j++; } else if (m) { out.push({ m, at: i }); i++; }
  }
  return out;
}

// ADR-0169 Amendment B: a flow's message to the person: the flow's name and its step's text, both from the owner's signed statement and
// shown as plain text (`FLOW_TEXT_MAX` is the hub's bound; the whole text is the row's tooltip), with the task's project and title.
const FLOW_TEXT_MAX = 1024;

function FlowRow({ n, flow, now }: { n: NoticeRowModel; flow: NonNullable<NoticeRowModel['flow']>; now: number }) {
  return <div className="team-msg team-msg--notice" data-notice-id={n.id}>
    <span aria-hidden className="kit-chip kit-tone-accent team-msg__mark"><Icon name="flow" className="size-3.5" /></span>
    <span className="team-msg__line">
      <span className="team-msg__from">{t('team-chat-flow-from', { flow: plain(flow.name, OWNER_MAX) })}</span>
      <span className="team-msg__to">{t('team-chat-flow-to')}</span>
      <When atMs={n.atMs} now={now} />
    </span>
    <span dir="auto" className="team-msg__body" title={visibleText(flow.text)}>{plainProse(flow.text, FLOW_TEXT_MAX)}</span>
    <span className="team-msg__foot">
      <span className="team-msg__tag" title={visible(n.project)}><Tag>{plain(n.project, OWNER_MAX)}</Tag></span>
      {n.title !== undefined && <span dir="auto" className="min-w-0 truncate text-muted">{plainProse(n.title, TITLE_MAX) || t('board-task-untitled')}</span>}
    </span>
  </div>;
}

/** A notice or a flow's message to the person, as every Team chat draws it: the side panel, a layout panel and the mailbox of the Team chat
 *  place and the phone (t-6613). */
export function NoticeRow({ n, now }: { n: NoticeRowModel; now: number }) {
  if (n.flow) return <FlowRow n={n} flow={n.flow} now={now} />;
  return <div className="team-msg team-msg--notice" data-notice-id={n.id}>
    <span aria-hidden className="kit-chip kit-tone-finished team-msg__mark"><Icon name="check" className="size-3.5" /></span>
    <span className="team-msg__line">
      <span className="team-msg__from">{n.personal ? t(n.byLeader ? 'team-chat-notice-your-leader' : 'team-chat-notice-yours') : visible(n.channel)}</span>
      <span className="team-msg__to">{t('team-chat-notice-accepted')}</span>
      <When atMs={n.atMs} now={now} />
    </span>
    <span dir="auto" className="team-msg__body">{n.title !== undefined ? plainProse(n.title, TITLE_MAX) || t('board-task-untitled') : t('team-chat-notice-unseen')}</span>
    <span className="team-msg__foot"><span className="team-msg__tag" title={visible(n.project)}><Tag>{plain(n.project, OWNER_MAX)}</Tag></span></span>
  </div>;
}

// A listed sender is drawn as its tile draws it (t-4667: its kind, else its name's first part, so its kind's mark). A sender this window does
// not list (another machine's agent, one already cleared) gets a neutral avatar with the first letter of its name.
function Avatar({ m, agent, size }: { m: MessageModel; agent?: AgentTileModel; size?: 'm' | 'l' }) {
  return <AgentAvatar agentId={agent?.id} accent={agent?.accent ?? 'var(--agent-slate)'} kind={agent ? kindOf(agent) : m.from.split('/').pop() ?? m.from} size={size} />;
}

/** To whom: an agent's name or a channel, or for a person's post to everyone (t-3741) the project as this window names it. */
export function toLabel(m: MessageModel): string {
  if (m.person && m.to === TEAM_CHANNEL) return t('team-chat-to-everyone', { project: visible(m.person.project ?? m.person.projectId) });
  return t('team-chat-to', { name: visible(m.to) });
}

/** Who wrote it: an agent's name, or for a person's post (t-3741) "You" when this window wrote it, else their name. A hub that names
 *  nobody (outside team mode) writes as its owner. */
export function fromLabel(m: MessageModel): string {
  if (!m.person) return visible(m.from);
  if (isOwnPost(m.person)) return t('team-chat-you');
  if (m.person.name) return visible(m.person.name);
  return m.person.personId === 'owner' ? t('team-chat-person-owner') : t('team-chat-person-someone');
}

function Meta({ m, machineTags = true }: { m: MessageModel; machineTags?: boolean }) {
  return <>
    {m.person ? <span className="team-msg__tag" title={t('team-chat-person-hint')}><Tag>{t('team-chat-person-tag')}</Tag></span> : null}
    {m.person?.delivered === 0 ? <span className="team-msg__tag" title={t('team-chat-post-nobody')}><Tag>{t('team-chat-post-nobody-tag')}</Tag></span> : null}
    {m.crossMachine && machineTags ? <span className="team-msg__tag" title={t('message-cross')}><Tag>{m.toMachine ? visible(m.toMachine) : t('message-cross')}</Tag><span className="sr-only">{t('message-cross')}</span></span> : null}
    {m.via ? <span className="team-msg__tag" title={t('message-via', { machine: visible(m.via) })}><Tag>{t('message-via-tag', { machine: visible(m.via) })}</Tag><span className="sr-only">{t('message-via', { machine: visible(m.via) })}</span></span> : null}
  </>;
}

/** How long ago, as the rest of the window says it ("6 min ago", t-4500), the exact time in its tooltip. */
export function When({ atMs, now, className = 'team-msg__time' }: { atMs: number; now: number; className?: string }) {
  if (!atMs) return null;
  return <time className={className || undefined} dateTime={new Date(atMs).toISOString()} title={new Date(atMs).toLocaleString(getLanguage())}>{agoWords(atMs, now)}</time>;
}

function MessageRow({ m, agent, now, machineTags, onOpen }: { m: MessageModel; agent?: AgentTileModel; now: number; machineTags: boolean; onOpen: (row: HTMLElement) => void }) {
  // "Show all" only when the two lines really cut the text: measured in the page (and again when the panel is resized).
  const body = useRef<HTMLSpanElement>(null);
  const [cut, setCut] = useState(false);
  useLayoutEffect(() => {
    const el = body.current;
    if (!el) return;
    const check = () => setCut(el.scrollHeight > el.clientHeight + 1);
    check();
    if (typeof ResizeObserver === 'undefined') return;
    const watch = new ResizeObserver(check);
    watch.observe(el);
    // A font that arrives late wraps the text again, and the two lines shown keep their box.
    const stopFonts = onFontsLoaded(check);
    return () => { stopFonts(); watch.disconnect(); };
  }, [m.body]);
  // t-3729: the message's right-click menu: the whole message, its text to copy, and its sender. Replying waits for the Team chat
  // composer; each item is also the row's click or the sender's row in the agent list.
  const open = useContext(AgentMenuContext).open;
  const roles = useAgentRoles();
  const row = useRef<HTMLButtonElement>(null);
  const menu = contextMenu(t('team-chat-menu', { name: fromLabel(m) }), () => [
    { label: t('team-chat-show-all'), run: () => { if (row.current) onOpen(row.current); } },
    { label: t('team-chat-copy-text'), run: () => { void copyOrSay(m.body); } },
    ...(agent && open && !agent.closed ? [{ label: t('team-chat-show-sender', { name: visible(agent.name) }), divider: true, run: () => open(agent.id) }] : []),
  ]);
  return <button ref={row} type="button" className="team-msg" aria-haspopup="dialog" onClick={(e) => onOpen(e.currentTarget)} {...menu}>
    <Avatar m={m} agent={agent} />
    <span className="team-msg__line">
      <span className="team-msg__from">{fromLabel(m)}</span>
      {agent && <RoleBadge {...roles.get(agent.id)} className="self-center" />}
      <span className="team-msg__to">{toLabel(m)}</span>
      <When atMs={m.atMs} now={now} />
    </span>
    <span ref={body} className="team-msg__body" data-team-msg-body>{visible(m.body)}</span>
    {(cut || (m.crossMachine && machineTags) || m.via || m.person) && <span className="team-msg__foot">
      {cut && <span className="team-msg__more" aria-hidden>{t('team-chat-show-all')}</span>}
      <Meta m={m} machineTags={machineTags} />
    </span>}
  </button>;
}

// The whole message, as text, in a dialog: Esc or Close returns to the row it was opened from. Escape stops here, so the side panel that
// holds the list stays open under it.
function MessageReader({ m, agent, now, onClose, returnTo }: { m: MessageModel; agent?: AgentTileModel; now: number; onClose: () => void; returnTo: RefObject<HTMLElement | null> }) {
  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open) onClose(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content aria-describedby={undefined} className="team-reader"
          onCloseAutoFocus={(e) => { e.preventDefault(); const row = returnTo.current; (row?.isConnected ? row : document.querySelector<HTMLElement>('button.team-msg'))?.focus(); }} onKeyDown={(e) => { if (e.key === 'Escape') e.stopPropagation(); }}>
          <header className="team-reader__head">
            {/* Its sender as it is now; the rows of the list show who wrote, not what each one does. */}
            {agent ? <StateAvatar agent={agent} size="l" say /> : <Avatar m={m} size="l" />}
            <div className="min-w-0 flex-1">
              <Dialog.Title className="team-reader__title">{fromLabel(m)}</Dialog.Title>
              <p className="team-msg__line m-0"><span className="team-msg__to">{toLabel(m)}</span><Meta m={m} /><When atMs={m.atMs} now={now} /></p>
            </div>
            <Dialog.Close className="ide-iconbtn flex-none" aria-label={t('team-chat-close')} title={t('team-chat-close')}><Icon name="close" /></Dialog.Close>
          </header>
          <div className="team-reader__body" data-team-reader-body><TaskRefText text={m.body} onFollow={onClose} /></div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
