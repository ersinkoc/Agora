import { NoticeWords } from './NoticeWords';
import { ChatDownload } from './ChatDownload';
import * as Dialog from '@radix-ui/react-dialog';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { t } from '../i18n';
import { mergeLines, notSentIds, type ChatLine, type ChatSource } from '../net/chat';
import { CommandError } from '../net/live';
import { refusalWhat } from '../net/errorText';
import { transcript } from '../net/transcript';
import { Item } from './ChatEntry';
import { DroppedPrompt, droppedWords } from './DroppedPrompt';
import { Button } from './kit';
import { useLinkHint } from './LinkHint';

const LIMIT = 1000;

type PageState = {
  lines: ChatLine[];
  version: Uint8Array;
  more: boolean;
  status: 'loading' | 'ready' | 'unavailable' | 'changed' | 'failed';
  /** t-19522: why it could not be read, when that is not "none was saved": refused, too old a machine, an agent it no longer has. */
  refused?: string;
};
const empty = (): PageState => ({ lines: [], version: new Uint8Array(), more: false, status: 'loading' });

export function EarlierChat({ load, trigger, close, downloadable, title = t('chat-archive-open') }: {
  title?: string;
  downloadable?: boolean;
  load: NonNullable<ChatSource['earlier']>;
  trigger: HTMLElement;
  close: () => void;
}) {
  const [page, setPage] = useState<PageState>(empty);
  const request = useRef(0);
  const log = useRef<HTMLDivElement>(null);
  const linkHint = useLinkHint();
  const anchor = useRef<number | undefined>(undefined);

  const read = async (before: number, version: Uint8Array) => {
    const id = ++request.current;
    setPage(current => ({ ...current, status: 'loading' }));
    try {
      const result = await load(before, version);
      if (id !== request.current) return;
      if (log.current) anchor.current = before ? log.current.scrollHeight - log.current.scrollTop : 0;
      setPage(current => ({
        lines: before ? mergeLines(current.lines, result.lines).slice(-LIMIT) : result.lines,
        version: result.archiveVersion,
        more: result.more && result.lines.length > 0,
        status: 'ready',
      }));
    } catch (error) {
      if (id !== request.current) return;
      const code = error instanceof CommandError ? error.code : '';
      // t-19522: only chat.history_unavailable says that no session was saved; a refusal (the hub's for a person's role names the command in
      // `action`), an older machine or an agent the machine no longer has says what it is.
      const refused = ['protocol.capability_missing', 'agent.not_found', 'auth.forbidden'].includes(code)
        ? refusalWhat({ code: code === 'auth.forbidden' && (error as CommandError).params?.action ? 'role' : code })?.what : undefined;
      const status = code === 'chat.history_changed' ? 'changed' : code === 'chat.history_unavailable' || refused ? 'unavailable' : 'failed';
      setPage(current => status === 'failed' ? { ...current, status } : { ...empty(), status, refused });
    }
  };

  useEffect(() => {
    void read(0, new Uint8Array());
    return () => { request.current++; };
  }, [load]);

  useLayoutEffect(() => {
    if (log.current && anchor.current !== undefined) {
      log.current.scrollTop = log.current.scrollHeight - anchor.current;
      anchor.current = undefined;
    }
  }, [page.lines]);

  const users = new Set(page.lines.filter(line => line.role === 'user').map(line => line.id));
  const notSent = notSentIds(page.lines);
  const notice = (line: ChatLine) => <DroppedPrompt line={line} held={users.has(droppedWords(line)?.id ?? 0)}>
    <p role="note"><NoticeWords line={line} /></p>
  </DroppedPrompt>;
  const older = () => void read(page.lines[0]?.id ?? 0, page.version);
  return (
    <Dialog.Root open onOpenChange={open => { if (!open) close(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        <Dialog.Content className="fixed inset-3 z-50 flex min-h-0 flex-col overflow-hidden rounded-l border border-line bg-surface-raised shadow-pop md:inset-x-[15vw] md:inset-y-[8vh]"
          aria-describedby={undefined} onCloseAutoFocus={event => {
            if (trigger.isConnected) { event.preventDefault(); trigger.focus(); }
          }}>
          <header className="flex items-center justify-between gap-3 border-b border-line px-4 py-3">
            <Dialog.Title className="m-0 text-base font-semibold normal-case tracking-normal text-ink">{title}</Dialog.Title>
            <Dialog.Close asChild><Button>{t('diff-close')}</Button></Dialog.Close>
          </header>
          {downloadable && page.status === 'ready' && page.lines.length > 0 &&
            <div className="flex flex-wrap items-center gap-2 border-b border-line px-4 py-2">
              <ChatDownload read={load} version={page.version} />
            </div>}
          <div className="relative flex min-h-0 flex-1 flex-col">
          {linkHint.hint}
          <div className="min-h-0 flex-1 overflow-y-auto p-4" ref={log} {...linkHint.on} tabIndex={0} aria-label={title}>
            <div className="mx-auto flex max-w-195 flex-col gap-4">
              {page.status === 'loading' && <p role="status">{t('chat-older-loading')}</p>}
              {page.status === 'changed' && <p role="status">{t('chat-archive-changed')}</p>}
              {page.status === 'unavailable' && <p role="status">{page.refused ?? t('chat-archive-unavailable')}</p>}
              {page.status === 'failed' && <Button onClick={older}>{t('chat-older-failed')}</Button>}
              {page.status === 'ready' && page.more && page.lines.length < LIMIT && <Button onClick={older}>{t('chat-older')}</Button>}
              {transcript(page.lines).map(item => <Item key={item.id} item={item} notice={notice}
                queued={item.kind === 'user' && notSent.has(item.line.id) ? 'not-sent' : undefined} />)}
            </div>
          </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
