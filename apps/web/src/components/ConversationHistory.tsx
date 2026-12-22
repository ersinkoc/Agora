import { searchFold } from '../searchFold';
import { useEffect, useMemo, useState, useSyncExternalStore } from 'react';
import * as Dialog from '@radix-ui/react-dialog';
import { getLanguage, t } from '../i18n';
import type { TranscriptItem } from '../net/transcript';
import { visible } from '../net/hidden';
import { Icon } from './Icon';
import { ChatDownload } from './ChatDownload';
import type { ChatSource } from '../net/chat';
import { Item } from './ChatEntry';
import { historyAsk } from '../net/historyAsk';

type Message = Extract<TranscriptItem, { kind: 'user' | 'reply' }>;
const body = (item: Message) => item.kind === 'user' ? item.line.text : item.text;

// Freeze the loaded messages on opening. Live output and paging cannot move the reader's cursor.
export function ConversationHistory({ items, name, older, agentId, trigger = true }: { older?: ChatSource['older']; items: TranscriptItem[]; name: string;
  /** With `trigger` false, the dialog has no button and opens when the agent's menu asks for `agentId` (historyAsk). */ agentId?: string; trigger?: boolean }) {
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
    setSnapshot(now ? items.filter((i): i is Message => i.kind === 'reply' || (i.kind === 'user' && !i.line.queued)) : undefined);
  };
  const asked = useSyncExternalStore(historyAsk.subscribe, historyAsk.get, historyAsk.get);
  useEffect(() => {
    if (trigger || agentId === undefined || asked !== agentId) return;
    historyAsk.done();
    change(true);
  });
  return <Dialog.Root open={open} onOpenChange={change}>
    {trigger && <Dialog.Trigger type="button" className="ide-chip h-7 gap-1.5 hover:border-accent pointer-coarse:min-h-11" title={t('chat-browse')} aria-label={t('chat-browse')}>
      <Icon name="history" className="size-4" /><span className="hidden @lg:inline">{t('chat-browse')}</span>
    </Dialog.Trigger>}
    <Dialog.Portal>
      <Dialog.Overlay className="kit-overlay" />
      <Dialog.Content className="kit-dialog w-[min(48rem,calc(100vw-1rem))] grid-cols-1 gap-3">
        <div className="flex items-center gap-2">
          <Icon name="history" className="size-5 text-accent" />
          <Dialog.Title className="kit-dialog__title flex-1">{t('chat-browse')}</Dialog.Title>
          <Dialog.Close className="ide-iconbtn pointer-coarse:size-11" aria-label={t('quota-details-close')}><Icon name="close" /></Dialog.Close>
        </div>
        <Dialog.Description className="m-0 text-xs text-muted">{t('chat-browse-hint')}</Dialog.Description>
        {older && <div className="flex flex-wrap items-center gap-2"><ChatDownload read={older} /></div>}
        <label className="flex items-center gap-2 rounded-m border border-line bg-surface-0 px-3 focus-within:border-accent">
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
        <div key={item?.id} className="h-[45dvh] min-w-0 overflow-auto rounded-m border border-line bg-surface-0 p-4">
          {item ? <>
            <div className="mb-3 flex items-center justify-between gap-2 text-xs text-muted">
              <strong className="truncate text-ink">{item.kind === 'user' ? t('chat-you') : visible(name)}</strong>
              {!!time && <time className="shrink-0">{new Date(time).toLocaleString(getLanguage())}</time>}
            </div>
            <Item item={item} notice={() => null} />
          </> : <p className="text-sm text-muted">{t('chat-no-match')}</p>}
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
