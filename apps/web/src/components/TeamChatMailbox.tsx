import { searchFold } from '../searchFold';
import { createContext, useContext, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { getLanguage, t } from '../i18n';
import { inUnit } from '../net/time';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { visibleText } from '../net/untrustedText';
import { isOwnPost, useMineVersion } from '../net/teamChatPost';
import { messageRoom, projectNames, roomKey } from '../net/chatRooms';
import type { NoticeRowModel } from '../net/notices';
import { TEAM_CHANNEL, type MessageModel } from '../net/view';
import { kindOf } from './AgentTile';
import { AgentAvatar, Button, FilterField, RoleBadge, SectionHead, SegmentedControl, Tag, Tile, Toggle } from './kit';
import { StateAvatar } from './StateAvatar';
import { Icon } from './Icon';
import { EmptyState } from './EmptyState';
import { TaskRefContext } from './TaskRef';
import { TeamChatComposer } from './TeamChatComposer';
import { fromLabel, NoticeRow, When } from './TeamChat';
import { useAgentRoles } from './useAgentRole';
import { foldActivityPairs, groupPatchParts, matchesMailboxSearch, parseMailboxMessage, previewLine, tokenizeInline, type BodyBlock, type GroupedAttachment, type InlineToken } from './chatMailboxParse';

/** A notice's words as its row shows them, for the search (t-6613). */
function noticeWords(n: NoticeRowModel): string {
  return searchFold([n.channel, n.title ?? '', n.project, n.flow?.name ?? '', n.flow?.text ?? ''].join('\n'));
}

/** The chips above the messages (ADR-0024 Amendment C rule 2, t-11057): they filter whatever is open, All messages, a room or a talk. */
export type ChatFilter = 'all' | 'to-me' | 'from-me' | 'needs-reply';
const FILTERS: readonly { value: ChatFilter; key: string }[] = [
  { value: 'all', key: 'team-chat-filter-all' }, { value: 'to-me', key: 'team-chat-folder-to-me' },
  { value: 'from-me', key: 'team-chat-folder-from-me' }, { value: 'needs-reply', key: 'team-chat-folder-needs-reply' },
];

/** Whether a message passes a chip: To me is what others wrote, From me what this person wrote, Needs a reply a question to them. */
export function passesFilter(filter: ChatFilter, m: MessageModel): boolean {
  if (filter === 'to-me') return !isOwnPost(m.person);
  if (filter === 'from-me') return isOwnPost(m.person);
  if (filter === 'needs-reply') return parseMailboxMessage(m).needsReply;
  return true;
}

/** The empty list's words: each view says what would be in it (t-11057). */
function emptyWords(o: { searching: boolean; filter: ChatFilter; activityHidden: boolean; scope: string }): { title: string; hint: string } {
  const pick = (k: string) => ({ title: t(`team-chat-empty-${k}-title`), hint: t(`team-chat-empty-${k}-hint`) });
  if (o.searching) return pick('search');
  if (o.filter !== 'all') return pick(o.filter);
  if (o.activityHidden) return pick('activity');
  if (o.scope === 'room') return pick('room');
  if (o.scope === 'talk') return pick('talk');
  return { title: t('empty-messages-title'), hint: t('empty-messages-hint') };
}

/** Whom a message went to, as Team chat names it (t-11057): a post to its project's channel (an agent's `#project`, a person's `#team`)
 *  went to "Everyone in <project>", the room it is in; another channel is its name without the hash; else the agent's name. */
export function toName(m: MessageModel, fleet: readonly AgentTileModel[], names: ReadonlyMap<string, string>): string {
  if (!m.to.startsWith('#')) return visible(m.to);
  if (m.person && m.to === TEAM_CHANNEL) return t('team-chat-post-everyone', { project: visible(m.person.project ?? m.person.projectId) });
  const channel = visible(m.to).replace(/^#/, '');
  if (channel !== 'project') return channel;
  const at = messageRoom(m, fleet);
  return at === undefined ? channel : t('team-chat-post-everyone', { project: visible(names.get(roomKey(at)) ?? at) });
}

// The title and mailbox can ask for the same row. Keep its tag only as long as the row itself lives.
const bodyTags = new WeakMap<MessageModel, string>();

/** Short FNV-1a tag over UTF-16 code units. A folded agent message has no single id in the window (ADR-0074). */
function bodyTag(m: MessageModel): string {
  const cached = bodyTags.get(m);
  if (cached !== undefined) return cached;
  const body = m.body;
  let h = 0x811c9dc5;
  for (let i = 0; i < body.length; i++) {
    h ^= body.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  const tag = (h >>> 0).toString(36);
  bodyTags.set(m, tag);
  return tag;
}

const oldKey = (m: MessageModel) => m.person?.messageId ? `p:${m.person.messageId}` : `${m.atMs}:${m.from}:${m.to}`;

export function msgKey(m: MessageModel): string {
  return m.person?.messageId ? oldKey(m) : `m:${oldKey(m)}~${bodyTag(m)}`;
}

/** Read and archive marks live in the mailbox. Only a phone address can carry an old key across an update.
 *  Its ordinal can only refer to the history still held on first use. Rewrite it before another eviction. */
export function upgradeMessageKey(messages: readonly MessageModel[], address: string): string | undefined {
  if (!/^\d+:/.test(address)) return undefined;
  for (const [m, key] of messageKeys(messages, oldKey)) {
    if (key === address) return messageKeys(messages).get(m);
  }
  return undefined;
}

/** Messages arrive newest first. Count equal keys from the oldest so a newly arrived identical copy
 *  gets the next suffix. Different bodies keep their own keys when earlier messages leave the history. */
export function messageKeys(messages: readonly MessageModel[], keyOf = msgKey): Map<MessageModel, string> {
  const seen = new Map<string, number>();
  const keys = new Map<MessageModel, string>();
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i]!;
    const base = keyOf(m);
    const n = (seen.get(base) ?? 0) + 1;
    seen.set(base, n);
    keys.set(m, n === 1 ? base : `${base}~${n}`);
  }
  return keys;
}

/** t-10952: a task's number in a message: the task's details on the Board when the window knows exactly one task by it (in the room's
 *  project when the mailbox is a room's), as a number in any other reader of the window opens (`TaskRef.tsx`); else the Board. */
function TaskChip({ id, text, project, onChip }: { id: string; text: string; project?: string; onChip?: (kind: string, value: string) => void }) {
  const target = useContext(TaskRefContext)?.(id, project);
  const label = target && t('palette-open-task', { id: text, title: visibleText(target.title) });
  return (
    <button type="button" className="chat-mailbox__chip chat-mailbox__chip--task"
      {...(target ? { 'data-task-ref': id.toLowerCase(), 'aria-label': label, title: label } : {})}
      onClick={() => { if (target) target.open(); else onChip?.('task', id); }}>
      <Tag>{text}</Tag>
    </button>
  );
}

/** Whether a chip opens anything here (F518763). One that does not is text: a button that does nothing is a broken one. */
const ChipOpens = createContext<(kind: string, value: string) => boolean>(() => true);

function InlineRuns({ tokens, onChip, project }: { tokens: readonly InlineToken[]; onChip?: (kind: string, value: string) => void; project?: string }) {
  const opens = useContext(ChipOpens);
  return <>
    {tokens.map((tok, i) => {
      if (tok.kind === 'text') return <span key={i}>{tok.text}</span>;
      if (tok.kind === 'bold') return <strong key={i}><InlineRuns tokens={tok.tokens} onChip={onChip} {...(project ? { project } : {})} /></strong>;
      if (tok.kind === 'code') return <code key={i} className="chat-mailbox__code-inline">{tok.text}</code>;
      if (tok.chip === 'task') return <TaskChip key={i} id={tok.value} text={tok.text} onChip={onChip} {...(project ? { project } : {})} />;
      if (!opens(tok.chip, tok.value)) return <span key={i}>{tok.text}</span>;
      return (
        <button key={i} type="button" className={`chat-mailbox__chip chat-mailbox__chip--${tok.chip}`}
          onClick={() => onChip?.(tok.chip, tok.value)}>
          <Tag>{tok.text}</Tag>
        </button>
      );
    })}
  </>;
}

function BodyBlocks({ blocks, onChip, project }: { blocks: readonly BodyBlock[]; onChip?: (kind: string, value: string) => void; project?: string }) {
  const where = project ? { project } : {};
  return <div className="chat-mailbox__body">
    {blocks.map((b, i) => {
      if (b.kind === 'paragraph') return <p key={i} dir="auto"><InlineRuns tokens={b.tokens} onChip={onChip} {...where} /></p>;
      if (b.kind === 'list') return (
        <ul key={i} className="chat-mailbox__ul">
          {b.items.map((item, j) => <li key={j} dir="auto"><InlineRuns tokens={item} onChip={onChip} {...where} /></li>)}
        </ul>
      );
      return <pre key={i} className="chat-mailbox__pre"><code>{b.text}</code></pre>;
    })}
  </div>;
}

// A row's end has room for "5m" in English; other languages say their own short word.
const shortRun = (n: number, unit: 'minute' | 'second') => getLanguage() === 'en' ? `${n}${unit[0]}` : inUnit(n, unit);

function AttachmentCard({ att }: { att: GroupedAttachment }) {
  const [open, setOpen] = useState(false);
  const partsLabel = att.partTotal !== undefined ? t('team-chat-parts-of', { count: att.partCount, total: att.partTotal }) : undefined;
  return <div className="chat-mailbox__att">
    <div className="chat-mailbox__att-head">
      <Icon name="files" className="size-4 text-muted" />
      <span className="chat-mailbox__att-name">{att.name}{partsLabel ? ` (${partsLabel})` : ''}</span>
      <span className="chat-mailbox__att-meta">{t('team-chat-attachment-parts', { size: `${att.bytes} B`, id: att.sha ?? '—' })}</span>
      <button type="button" className="kit-btn kit-btn--sm" onClick={() => setOpen((v) => !v)}>
        {t(open ? 'team-chat-attachment-hide' : 'team-chat-attachment-raw')}
      </button>
    </div>
    {open && <pre className="chat-mailbox__pre chat-mailbox__att-raw"><code>{att.raw}</code></pre>}
  </div>;
}

export function TeamChatMailbox({
  messages,
  notices = [],
  fleet,
  now,
  title,
  facts,
  folderKey,
  roomProjectId,
  machineTags = true,
  hideComposer = false,
  titled = true,
  foldComposer = false,
  open,
  filter = 'all',
  activity = false,
  scope = 'all',
  oldest,
  onOpenAgent,
  onOpenBoard,
  onOpenFiles,
  onOpenChanges,
}: {
  messages: readonly MessageModel[];
  notices?: readonly NoticeRowModel[];
  fleet: readonly AgentTileModel[];
  now: number;
  title: string;
  facts?: string;
  folderKey: string;
  roomProjectId?: string;
  machineTags?: boolean;
  hideComposer?: boolean;
  /** t-6063: false where the screen's own top bar already names the folder (the phone): the list keeps the title as its name. */
  titled?: boolean;
  /** t-6063: the composer is one line, Reply to the sender, until Reply opens it (the phone, where it would cover the message). */
  foldComposer?: boolean;
  /** t-6063: the open message comes from outside (the phone's address): `key` is the one open (none: the list), `onOpen` opens one or,
   * with none, goes back to the list. Without it the mailbox keeps its own (the window). */
  open?: { key: string | undefined; onOpen: (key: string | undefined) => void };
  /** t-11057: the chip and the Show activity switch the view opens with (an old filter address: `#/chat/to-me`, `#/chat/activity`). */
  filter?: ChatFilter;
  activity?: boolean;
  /** t-11057: which kind of list this is (`all`, `room`, `talk`, `agent`, `channel`), for its empty text. */
  scope?: string;
  /** F518766: the window holds this many messages and no older ones (none: it holds them all). Said at the end of the list, since the
   *  search and the chips look only at these. */
  oldest?: number;
  onOpenAgent?: (id: string) => void;
  onOpenBoard?: (taskId: string) => void;
  onOpenFiles?: (path: string) => void;
  onOpenChanges?: (hash: string) => void;
}) {
  useMineVersion();
  const roles = useAgentRoles();
  const [query, setQuery] = useState('');
  const [showActivity, setShowActivity] = useState(activity);
  const [chip, setChip] = useState<ChatFilter>(filter);
  const activityId = useId();
  const [readIds, setReadIds] = useState<ReadonlySet<string>>(() => new Set());
  const [archivedIds, setArchivedIds] = useState<ReadonlySet<string>>(() => new Set());
  const [selectedKey, setSelectedKey] = useState<string | undefined>();
  const [readingHere, setReadingHere] = useState(false);
  const [replyNonce, setReplyNonce] = useState(0);
  const [composing, setComposing] = useState(false);
  const [replySubject, setReplySubject] = useState<string>();
  const rootRef = useRef<HTMLDivElement>(null);
  const readerRef = useRef<HTMLDivElement>(null);

  const [scrollTop, setScrollTop] = useState(0);
  const [viewH, setViewH] = useState(600);
  const listRef = useRef<HTMLDivElement>(null);
  const [rowHeight, setRowHeight] = useState(110);

  useEffect(() => {
    setShowActivity(activity);
    setChip(filter);
    setQuery('');
    setSelectedKey(undefined);
    setReadingHere(false);
    setScrollTop(0);
  }, [folderKey, filter, activity]);

  // Activity (who started or finished what) is one switch for every view, off at first (t-11057); on, a start and its done fold into one row.
  const activityCount = useMemo(() => messages.filter((m) => parseMailboxMessage(m).isActivity).length, [messages]);
  const keys = useMemo(() => messageKeys(messages), [messages]);
  const parsed = useMemo(() => {
    const q = searchFold(query.trim());
    const keyOf = (m: MessageModel) => keys.get(m) ?? msgKey(m);
    const filtered = messages.filter((m) => {
      const k = keyOf(m);
      if (archivedIds.has(k)) return false;
      const p = parseMailboxMessage(m);
      if (!showActivity && p.isActivity) return false;
      if (!passesFilter(chip, m)) return false;
      if (q && !matchesMailboxSearch(p, q)) return false;
      return true;
    });
    const folded = showActivity ? foldActivityPairs(filtered) : filtered.map((m) => ({ m, p: parseMailboxMessage(m), durationMs: undefined }));
    return folded.map(({ m, p, durationMs }) => ({ m, key: keyOf(m), p, durationMs }));
  }, [messages, keys, archivedIds, showActivity, chip, query]);
  // t-6613: To me also lists a flow's message, which is addressed to the person; From me and Needs a reply hold no notice.
  const chipNotices = useMemo(() => (chip === 'all' ? notices : chip === 'to-me' ? notices.filter((n) => !!n.flow) : []), [notices, chip]);

  // t-6613: the notices (an accepted task, a flow's message to the person) are rows of the list too, as in the side panel's Team chat: by
  // time among the messages, newest first, a notice before a message of the same time. They are read where they stand: not opened, marked
  // or archived, and the search finds them by their words.
  const rows = useMemo(() => {
    const q = searchFold(query.trim());
    const found = q ? chipNotices.filter((n) => noticeWords(n).includes(q)) : chipNotices;
    const out: ({ notice: NoticeRowModel; item?: undefined } | { notice?: undefined; item: (typeof parsed)[number] })[] = [];
    let i = 0;
    let j = 0;
    while (i < parsed.length || j < found.length) {
      const item = parsed[i];
      const n = found[j];
      if (n && (!item || n.atMs >= item.m.atMs)) { out.push({ notice: n }); j++; } else if (item) { out.push({ item }); i++; }
    }
    return out;
  }, [parsed, chipNotices, query]);

  const virtualize = rows.length > 80;
  // Keep the same rows mounted when the two-line list changes to the taller layout beside the reader.
  const nextTop = useRef<number | null>(null);
  const savedTop = useRef(0);
  const pendingFocus = useRef<'reader' | 'list' | 'move' | null>(null);
  useLayoutEffect(() => {
    const list = listRef.current;
    if (!virtualize || !list || typeof ResizeObserver === 'undefined') return;
    const measure = () => {
      const height = parseFloat(getComputedStyle(list).getPropertyValue('--chat-row-estimate')) || 110;
      if (rowHeight === height) return;
      const top = pendingFocus.current === 'list' ? savedTop.current : list.scrollTop * height / rowHeight;
      nextTop.current = top;
      setScrollTop(top);
      setRowHeight(height);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(list);
    return () => observer.disconnect();
  }, [virtualize, readingHere, rowHeight]);
  const startIdx = virtualize ? Math.max(0, Math.floor(scrollTop / rowHeight) - 8) : 0;
  const endIdx = virtualize ? Math.min(rows.length, Math.ceil((scrollTop + viewH) / rowHeight) + 8) : rows.length;
  const visibleRows = rows.slice(startIdx, endIdx);

  // An open message the folder no longer holds (archived, or gone from the history) shows the list rather than another message.
  const active = open?.key !== undefined ? parsed.find((x) => x.key === open.key) : parsed.find((x) => x.key === selectedKey) ?? parsed[0];
  const reading = open ? open.key !== undefined && active !== undefined : readingHere && active !== undefined && active.key === selectedKey;
  // A message opened from the address is read, as one tapped.
  // Another message, or the list, folds the composer again (a draft keeps it open: TeamChatComposer).
  const activeKey = active?.key;
  useLayoutEffect(() => {
    if (reading && readerRef.current) readerRef.current.scrollTop = 0;
  }, [activeKey, reading]);
  const picked = active !== undefined && (reading || selectedKey === active.key);
  const viewed = reading ? active : undefined;
  const reply = () => {
    setReplySubject(active?.p.subject);
    setReplyNonce((n) => n + 1);
    setComposing(true);
  };
  useEffect(() => { setComposing(false); }, [activeKey, reading]);
  const openKey = open?.key;
  useEffect(() => {
    if (openKey === undefined) return;
    setSelectedKey(openKey);
    setReadIds((prev) => (prev.has(openKey) ? prev : new Set(prev).add(openKey)));
  }, [openKey]);
  const names = useMemo(() => projectNames(fleet), [fleet]);
  const senderOf = (m: MessageModel) => (m.fromId ? fleet.find((a) => a.id === m.fromId) : undefined);

  // Opening the reader makes the two-line rows taller. Return to the same point in the compact list.
  const selectRow = (key: string) => {
    if (!reading && !open) savedTop.current = listRef.current?.scrollTop ?? 0;
    setSelectedKey(key);
    setReadIds((prev) => {
      if (prev.has(key)) return prev;
      const next = new Set(prev);
      next.add(key);
      return next;
    });
    if (open) open.onOpen(key);
    else setReadingHere(true);
  };

  // Wait until the target pane is visible before moving focus on stacked layouts.
  useLayoutEffect(() => {
    if (nextTop.current !== null && listRef.current) {
      listRef.current.scrollTop = nextTop.current;
      nextTop.current = null;
    }
  }, [rowHeight]);
  useLayoutEffect(() => {
    if (!pendingFocus.current && (!reading || open)) return;
    const row = listRef.current?.querySelector<HTMLElement>('.chat-mailbox__row[aria-selected="true"]');
    if (pendingFocus.current === 'list' && listRef.current) listRef.current.scrollTop = savedTop.current;
    row?.scrollIntoView?.({ block: 'nearest' });
    if (pendingFocus.current === 'reader' && reading) readerRef.current?.focus();
    if (pendingFocus.current === 'move' || pendingFocus.current === 'list') {
      (row ?? rootRef.current)?.focus({ preventScroll: true });
    }
    pendingFocus.current = null;
  }, [reading, activeKey, open, rowHeight]);

  const closeReader = () => {
    if (open) { open.onOpen(undefined); return; }
    pendingFocus.current = 'list';
    setReadingHere(false);
  };

  const markAllRead = () => {
    setReadIds((prev) => {
      const next = new Set(prev);
      for (const item of parsed) next.add(item.key);
      return next;
    });
  };

  const markUnread = (key: string) => {
    setReadIds((prev) => {
      const next = new Set(prev);
      next.delete(key);
      return next;
    });
  };

  const archive = (key: string) => {
    const idx = parsed.findIndex((x) => x.key === key);
    const next = parsed[idx + 1] ?? parsed[idx - 1];
    setArchivedIds((prev) => new Set(prev).add(key));
    setSelectedKey(next?.key);
    if (open) open.onOpen(undefined);
    else closeReader();
  };

  // An agent writes `agent-35` for one on its own machine, and `<machine>/agent-35` for another's.
  const agentNamed = (value: string) => {
    const machine = active?.m.fromId?.split('/')[0];
    const id = value.includes('/') || !machine ? value : `${machine}/${value}`;
    return fleet.find((a) => a.id === id) ?? fleet.find((a) => a.name === value);
  };
  const handleChip = (kind: string, value: string) => {
    if (kind === 'task') onOpenBoard?.(value);
    else if (kind === 'path') onOpenFiles?.(value);
    else if (kind === 'hash') onOpenChanges?.(value);
    else if (kind === 'agent') {
      const match = agentNamed(value);
      if (match) onOpenAgent?.(match.id);
    }
  };
  const opens = (kind: string, value: string) => (kind === 'path' ? !!onOpenFiles : kind === 'hash' ? !!onOpenChanges : kind === 'agent' ? !!onOpenAgent && !!agentNamed(value) : true);

  const enterReader = (key: string) => {
    if (reading) readerRef.current?.focus();
    else if (!open) pendingFocus.current = 'reader';
    selectRow(key);
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (e.key === 'Escape' && (tag === 'INPUT' || tag === 'TEXTAREA')) {
      e.preventDefault();
      rootRef.current?.focus();
      return;
    }
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
    if (e.key === 'Escape' && reading && !open) {
      e.preventDefault();
      closeReader();
      return;
    }
    if (e.key === '/') {
      e.preventDefault();
      rootRef.current?.querySelector<HTMLInputElement>('.chat-mailbox__search input')?.focus();
      return;
    }
    if (!parsed.length) return;
    const idx = Math.max(0, parsed.findIndex((x) => x.key === active?.key));
    if (e.key === 'j') {
      e.preventDefault();
      const next = parsed[Math.min(parsed.length - 1, idx + 1)];
      if (next && next.key !== active?.key) pendingFocus.current = 'move';
      if (next) selectRow(next.key);
    } else if (e.key === 'k') {
      e.preventDefault();
      const prev = parsed[Math.max(0, idx - 1)];
      if (prev && prev.key !== active?.key) pendingFocus.current = 'move';
      if (prev) selectRow(prev.key);
    } else if (e.key === 'Enter' && active && tag !== 'BUTTON') {
      e.preventDefault();
      enterReader(active.key);
    } else if (!picked || !active || (e.target as HTMLElement).matches('.chat-mailbox__row[aria-selected="false"]')) {
      return;
    } else if (e.key === 'e') {
      e.preventDefault();
      archive(active.key);
    } else if (e.key === 'r') {
      e.preventDefault();
      if (!reading) selectRow(active.key);
      reply();
    }
  };

  const isUnread = (key: string, m: MessageModel) => !isOwnPost(m.person) && !readIds.has(key);
  const anyUnread = parsed.some((x) => isUnread(x.key, x.m));
  const empty = emptyWords({ searching: query.trim() !== '', filter: chip, activityHidden: !showActivity && activityCount > 0, scope });

  const threadItems = useMemo(() => {
    if (!active) return [];
    const chan = active.p.channel;
    return parsed.filter((x) => x.key !== active.key && (
      (chan && x.p.channel === chan)
      || (active.m.fromId && (x.m.fromId === active.m.fromId || x.m.toId === active.m.fromId))
      || (active.p.tasks[0] && x.p.tasks.includes(active.p.tasks[0]))
    )).slice(0, 4);
  }, [active, parsed]);

  const composer = !hideComposer && (
    <div className="chat-mailbox__compose">
      <TeamChatComposer messages={messages} place="chat" fleet={fleet} replyToAgentId={viewed?.m.fromId} replyNonce={replyNonce} replySubject={replySubject}
        {...(roomProjectId ? { room: { projectId: roomProjectId } } : { follow: { projectId: viewed ? messageRoom(viewed.m, fleet) : undefined } })}
        {...(foldComposer ? { folded: { open: composing, onOpen: reply } } : {})} />
    </div>
  );

  return (
    <ChipOpens.Provider value={opens}>
    <div ref={rootRef} className={`chat-mailbox ${reading ? 'chat-mailbox--reading' : ''}${picked ? ' chat-mailbox--picked' : ''}`} tabIndex={-1} onKeyDown={onKeyDown}>
      <div className="chat-mailbox__list-pane">
        <header className="chat-mailbox__head">
          {(titled || facts) && <div className="chat-mailbox__title">
            {titled
              ? <SectionHead title={title} hint={facts} tile={<Tile icon={roomProjectId ? 'folder' : 'chat'} colour={roomProjectId ? 'teal' : 'violet'} />} />
              : <bdi className="chat-mailbox__facts">{facts}</bdi>}
          </div>}
          <div className="chat-mailbox__controls">
            <FilterField value={query} onChange={setQuery} label={t('team-chat-search-hint')} placeholder={t('team-chat-search')} title={t('team-chat-search-hint')}
              className="chat-mailbox__search" />
            {anyUnread && (
              <Button size="sm" variant="soft" onClick={markAllRead} data-chat-mark-all="">
                {t('team-chat-mark-all-read')}
              </Button>
            )}
          </div>
          <div className="chat-mailbox__filters">
            <SegmentedControl variant="chips" label={t('team-chat-filters')} value={chip} onChange={setChip}
              items={FILTERS.map((f) => ({ value: f.value, label: t(f.key) }))} />
            {(activityCount > 0 || showActivity) && (
              <div className="chat-mailbox__activity" data-chat-activity="">
                <span id={activityId}>{t('team-chat-show-activity')}</span>
                <Toggle checked={showActivity} onChange={setShowActivity} labelledBy={activityId} />
              </div>
            )}
          </div>
        </header>

        <div ref={listRef} className="chat-mailbox__list" role="listbox" aria-label={title}
          onScroll={(e) => {
            if (!virtualize) return;
            setScrollTop(e.currentTarget.scrollTop);
            setViewH(e.currentTarget.clientHeight || 600);
          }}>
          {rows.length === 0 ? (
            <EmptyState icon="chat" title={empty.title} hint={empty.hint} />
          ) : <>
            {virtualize && startIdx > 0 && <div style={{ height: startIdx * rowHeight, flexShrink: 0 }} aria-hidden="true" />}
            {visibleRows.map((row) => {
            if (row.notice) return <div key={`notice:${row.notice.id}`} role="option" aria-selected={false} aria-disabled="true" className="chat-mailbox__notice"><NoticeRow n={row.notice} now={now} /></div>;
            const { m, key, p, durationMs } = row.item;
            const agent = senderOf(m);
            const role = agent ? roles.get(agent.id) : undefined;
            const unread = isUnread(key, m);
            const selected = active?.key === key;
            const fromText = fromLabel(m);
            const recipient = toName(m, fleet, names);
            const att0 = p.attachments[0];
            const more = previewLine(p)?.replace(/^[-*+•]\s+/, '').replace(/`([^`]+)`/g, '$1');
            const durText = durationMs === undefined ? undefined : durationMs >= 60_000 ? shortRun(Math.round(durationMs / 60_000), 'minute') : shortRun(Math.max(1, Math.round(durationMs / 1000)), 'second');
            return (
              <button key={key} type="button" role="option" aria-selected={selected}
                className={`chat-mailbox__row ${selected ? 'is-selected' : ''} ${unread ? 'is-unread' : ''}`}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') { e.preventDefault(); enterReader(key); }
                }}
                onClick={() => selectRow(key)}>
                <span className="chat-mailbox__dot" aria-hidden="true" />
                <div className="chat-mailbox__row-avatar">
                  {agent ? <AgentAvatar agentId={agent.id} accent={agent.accent} kind={kindOf(agent)} size="s" />
                    : <span className="chat-mailbox__person-mark"><Icon name="chat" className="size-3.5" /></span>}
                </div>
                <div className="chat-mailbox__row-main">
                  <div className="chat-mailbox__row-top">
                    <bdi className="chat-mailbox__from" title={fromText}>{fromText}</bdi>
                    {m.person && <Tag>{t('team-chat-person-tag')}</Tag>}
                    {role && <RoleBadge role={role.role} away={role.away} />}
                    {att0 && <span className="chat-mailbox__file" title={att0.name} aria-hidden="true"><Icon name="files" className="size-3.5" /></span>}
                    <When atMs={m.atMs} now={now} className="chat-mailbox__time" />
                    <div className="chat-mailbox__row-sub">
                      <span className="chat-mailbox__to" title={recipient}>→ <bdi>{recipient}</bdi></span>
                      {m.toMachine && machineTags && <><span aria-hidden="true">·</span><bdi className="chat-mailbox__machine" title={visible(m.toMachine)}>{visible(m.toMachine)}</bdi></>}
                      {durText && <Tag>{durText}</Tag>}
                    </div>
                  </div>
                  <div className="chat-mailbox__summary">
                    <div className={`chat-mailbox__subject${att0 || more ? '' : ' chat-mailbox__subject--whole'}`} dir="auto" title={p.subject}>{p.subject}</div>
                    {att0 ? <div className="chat-mailbox__preview" dir="auto" title={att0.name}><Tag>{att0.name}</Tag></div>
                      : more ? <div className="chat-mailbox__preview" dir="auto" title={more}><span>{more}</span></div> : null}
                  </div>
                </div>
              </button>
            );
          })}
            {virtualize && endIdx < rows.length && <div style={{ height: (rows.length - endIdx) * rowHeight, flexShrink: 0 }} aria-hidden="true" />}
          </>}
          {oldest !== undefined && <p data-chat-oldest="" className="m-0 px-3 py-2 text-xs text-muted">{t('team-chat-oldest', { count: oldest })}</p>}
        </div>
      </div>

      <section ref={readerRef} className="chat-mailbox__reader-pane" tabIndex={-1} aria-label={active?.p.subject ?? t('team-chat-select-message')}>
        {active ? (() => {
          const { m, key, p } = active;
          const agent = senderOf(m);
          const role = agent ? roles.get(agent.id) : undefined;
          const fromText = fromLabel(m);
          const groupedAtts = groupPatchParts(p.attachments, messages);
          return <>
            <header className="chat-mailbox__reader-head">
              <Button variant="ghost" size="sm" className="chat-mailbox__back" onClick={closeReader}>
                {t('team-chat-back-list')}
              </Button>
              <div className="chat-mailbox__reader-who">
                {agent ? <StateAvatar agent={agent} say /> : <Tile icon="chat" colour="slate" />}
                <div className="chat-mailbox__reader-meta">
                  <div className="chat-mailbox__reader-line">
                    <strong><bdi>{fromText}</bdi></strong>
                    {role && <RoleBadge role={role.role} away={role.away} />}
                    <When atMs={m.atMs} now={now} className="chat-mailbox__time" />
                  </div>
                  <div className="chat-mailbox__reader-line text-muted">
                    <span>→ <bdi>{toName(m, fleet, names)}</bdi></span>
                    {m.toMachine && <Tag><bdi>{visible(m.toMachine)}</bdi></Tag>}
                  </div>
                </div>
              </div>
              <h3 className="chat-mailbox__reader-subject" dir="auto"><InlineRuns tokens={tokenizeInline(p.subject)} onChip={handleChip} {...(roomProjectId ? { project: roomProjectId } : {})} /></h3>
            </header>
            <div className="chat-mailbox__reader-toolbar">
              <Button size="sm" variant="tint" onClick={reply}>{t('team-chat-reply')}</Button>
              <Button size="sm" variant="soft" onClick={() => markUnread(key)}>{t('team-chat-mark-unread')}</Button>
              <Button size="sm" variant="soft" onClick={() => archive(key)}>{t('team-chat-archive')}</Button>
            </div>

            <div className="chat-mailbox__reader-scroll">
              <BodyBlocks blocks={p.blocks} onChip={handleChip} {...(roomProjectId ? { project: roomProjectId } : {})} />
              {groupedAtts.map((att, i) => <AttachmentCard key={`${att.name}-${i}`} att={att} />)}
              {threadItems.length > 0 && (
                <div className="chat-mailbox__thread">
                  <div className="chat-mailbox__thread-title">{t('team-chat-thread-count', { count: threadItems.length + 1 })}</div>
                  {threadItems.map((th) => (
                    <button key={th.key} type="button" className="chat-mailbox__thread-row" onClick={() => selectRow(th.key)}>
                      <strong><bdi>{fromLabel(th.m)}</bdi></strong>
                      <span className="chat-mailbox__thread-subj" dir="auto">{th.p.subject}</span>
                      <When atMs={th.m.atMs} now={now} className="chat-mailbox__time" />
                    </button>
                  ))}
                </div>
              )}
            </div>
          </>;
        })() : (
          <div className="chat-mailbox__reader-empty">
            <EmptyState icon="chat" title={t('team-chat-select-message')} hint={t('empty-messages-hint')} />
          </div>
        )}
        {open && composer}
      </section>
      {!open && composer}
    </div>
    </ChipOpens.Provider>
  );
}
