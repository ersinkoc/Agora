import { restoreDialogFocus, type DialogFocusTarget } from './kit/dialogFocus';
import { searchFold } from '../searchFold';
import { useEffect, useMemo, useRef, useState, useSyncExternalStore } from 'react';
import * as Dialog from './kit/Dialog';
import { getLanguage, t } from '../i18n';
import type { TranscriptItem } from '../net/transcript';
import { visible } from '../net/hidden';
import { Icon } from './Icon';
import { ChatDownload } from './ChatDownload';
import type { ChatSource } from '../net/chat';
import { Item } from './ChatEntry';
import { historyAsk } from '../net/historyAsk';
import { isolated } from './pairChoice';
import { startsConversation, type ChatLine } from '../net/chat';

type Message = Extract<TranscriptItem, { kind: 'user' | 'reply' }>;
const messages = (items: TranscriptItem[]) => items.filter((i): i is Message => i.kind === 'reply' || (i.kind === 'user' && !i.line.queued));
const body = (item: Message) => item.kind === 'user' ? item.line.text : item.text;

/** F519065 (t-13705): whether the chat holds its conversation from the beginning, as the chat itself decides before it says "Nothing said
 *  yet.": its source is there, its machine is not away, nothing was trimmed, and it holds no line or the first one starts the
 *  conversation or there is nothing older. Otherwise an empty History has only not loaded the messages yet. */
export const beginningLoaded = ({ source, away, lines, trimmed, past }: { source: boolean; away: boolean; lines: readonly ChatLine[]; trimmed: number;
  past: 'more' | 'loading' | 'none' | 'failed' }): boolean =>
  source && !away && (lines.length === 0 || (trimmed === 0 && (startsConversation(lines[0]!.id) || past === 'none')));

/** What an empty History says: nothing was said (the beginning is loaded), its machine is away (shown when it is back), older messages
 *  can be loaded in the conversation now, or only that none are loaded here. */
export type HistoryEmpty = { kind: 'said' } | { kind: 'away'; machine: string } | { kind: 'older' } | { kind: 'none' };

export function historyEmpty(at: Parameters<typeof beginningLoaded>[0] & { machine: string; older: boolean }): HistoryEmpty {
  if (at.away) return { kind: 'away', machine: at.machine };
  if (beginningLoaded(at)) return { kind: 'said' };
  return at.source && at.older && at.past !== 'none' ? { kind: 'older' } : { kind: 'none' };
}

const emptyWords = (e: HistoryEmpty): string => e.kind === 'said' ? t('chat-empty-watching')
  : e.kind === 'away' ? t('terminal-past-away', { name: isolated(e.machine) })
  : e.kind === 'older' ? `${t('chat-browse-none-loaded')} ${t('chat-browse-load-older')}` : t('chat-browse-none-loaded');

// Freeze the first nonempty batch. Live output and paging cannot move the reader's cursor.
export function ConversationHistory({ items, name, older, agentId, fallbackFocus, trigger = true, empty = { kind: 'none' } }: { older?: ChatSource['older']; items: TranscriptItem[]; name: string;
  /** With `trigger` false, the dialog has no button and opens when the agent's menu asks for `agentId` (historyAsk). */ agentId?: string; trigger?: boolean; fallbackFocus?: DialogFocusTarget;
  /** What an empty History says ([`historyEmpty`]): "Nothing said yet." only when the chat holds the conversation from its beginning. */ empty?: HistoryEmpty }) {
  const opener = useRef<HTMLButtonElement>(null);
  const [snapshot, setSnapshot] = useState<Message[]>();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [offset, setOffset] = useState(0);
  const hits = useMemo(() => {
    const term = searchFold(query.trim());
    return snapshot?.filter(item => !term || searchFold(body(item)).includes(term)) ?? [];
  }, [snapshot, query]);
  const pos = hits.length - 1 - offset;
  const item = hits[pos];
  const time = item && (item.kind === 'user' ? item.line.atMs : item.atMs);
  const change = (now: boolean) => {
    setOpen(now);
    setQuery('');
    setOffset(0);
    setSnapshot(now ? messages(items) : undefined);
  };
  // An empty dialog has no selection to lose. Keep its search while the conversation loads.
  const waiting = snapshot?.length === 0;
  useEffect(() => {
    if (!waiting || empty.kind === 'away') return;
    const loaded = messages(items);
    if (loaded.length) setSnapshot(loaded);
  }, [waiting, empty.kind, items]);
  const asked = useSyncExternalStore(historyAsk.subscribe, historyAsk.get, historyAsk.get);
  useEffect(() => {
    if (agentId === undefined || asked !== agentId) return;
    historyAsk.done();
    change(true);
  });
  return <Dialog.Root open={open} onOpenChange={change}>
    {trigger && <Dialog.Trigger ref={opener} type="button" className="ide-chip h-7 gap-1.5 hover:border-accent pointer-coarse:min-h-11" title={t('chat-browse')} aria-label={t('chat-browse')}>
      <Icon name="history" className="size-4" /><span className="hidden @lg:inline">{t('chat-browse')}</span>
    </Dialog.Trigger>}
    <Dialog.Portal>
      <Dialog.Overlay className="kit-overlay" />
      <Dialog.Content className="kit-dialog w-[min(48rem,calc(100vw-1rem))] grid-cols-1 gap-3"
        onCloseAutoFocus={fallbackFocus ? event => {
          if (document.activeElement !== document.body) { event.preventDefault(); return; }
          restoreDialogFocus(event, () => opener.current, fallbackFocus);
        } : undefined}>
        <div className="flex items-center gap-2">
          <Icon name="history" className="size-5 text-accent" />
          <Dialog.Title className="kit-dialog__title flex-1">{t('chat-browse')}</Dialog.Title>
          <Dialog.Close className="ide-iconbtn pointer-coarse:size-11" aria-label={t('quota-details-close')}><Icon name="close" /></Dialog.Close>
        </div>
        <Dialog.Description className="m-0 text-xs text-muted">{t('chat-browse-hint')}</Dialog.Description>
        {older && <div className="flex flex-wrap items-center gap-2"><ChatDownload read={older} /></div>}
        <label className="flex items-center gap-2 rounded-m border border-input-line bg-input px-3 focus-within:border-accent">
          <Icon name="search" />
          <input type="search" className="min-w-0 flex-1 bg-transparent py-2 text-sm" aria-label={t('chat-find')} placeholder={t('chat-find')} value={query}
            onChange={event => { setQuery(event.target.value); setOffset(0); }} />
        </label>
        <div className="flex items-center gap-2">
          <button type="button" className="ide-iconbtn pointer-coarse:size-11" disabled={pos <= 0} onClick={() => setOffset(offset + 1)} aria-label={t('chat-prev')}><Icon name="chevron" className="size-4 rotate-180" /></button>
          <input type="range" min={0} max={Math.max(0, hits.length - 1)} value={Math.max(0, pos)} disabled={hits.length < 2}
            aria-label={t('chat-browse')} className="min-w-0 flex-1 accent-accent" onChange={event => setOffset(hits.length - 1 - event.target.valueAsNumber)} />
          <span className="ide-chip tabular-nums" aria-live="polite">{pos + 1} / {hits.length}</span>
          <button type="button" className="ide-iconbtn pointer-coarse:size-11" disabled={!offset} onClick={() => setOffset(offset - 1)} aria-label={t('chat-next')}><Icon name="chevron" /></button>
        </div>
        <div key={item?.id} className="h-[45dvh] min-w-0 overflow-auto rounded-m border border-edge bg-surface-0 p-4">
          {item ? <>
            <div className="mb-3 flex items-center justify-between gap-2 text-xs text-muted">
              <strong className="truncate text-ink">{item.kind === 'user' ? t('chat-you') : visible(name)}</strong>
              {!!time && <time className="shrink-0">{new Date(time).toLocaleString(getLanguage())}</time>}
            </div>
            <Item item={item} notice={() => null} />
          </> : <p className="text-sm text-muted">{snapshot?.length ? t('chat-no-match') : emptyWords(empty)}</p>}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
