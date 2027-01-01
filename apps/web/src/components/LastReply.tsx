import { writeClipboardText } from '../net/clipboard';
import * as Dialog from './kit/Dialog';
import { createContext, useContext, useEffect, useMemo, useRef, useState } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { visible } from '../net/hidden';
import { lastReplyAsk, lastReplyReasonKey, useLastReplyAsk, type LastReplyAnswer } from '../net/lastReply';
import { MAX_OFFER, showableText } from '../terminal/clipboard';
import { OfferPreview, OfferSize } from '../terminal/TerminalFloat';
import { Icon } from './Icon';
import { Button } from './kit';
import { ClipboardShare, fitsClipboardText } from './clipboardShare';

/** ADR-0150: what the window can do for an agent's last reply: whether to offer it for an agent, and asking its machine for it. Absent
 * without a hub (the gallery and the demo). A context, so the agent's menu reads it wherever it is drawn. */
export interface LastReplyAccess {
  offered: (agent: AgentTileModel) => boolean;
  read: (agent: AgentTileModel) => Promise<LastReplyAnswer>;
}
export const LastReplyContext = createContext<LastReplyAccess | undefined>(undefined);

type Shown =
  | { at: 'loading' }
  | { at: 'failed'; code: string }
  | { at: 'reply'; text: string; cut: boolean }
  // The reply holds what a clipboard offer refuses (controls, direction-changing or invisible characters): shown with them spelled out,
  // never offered for copying, so what is pasted is always what was read.
  | { at: 'refused'; text: string };

// At most what a clipboard offer may be (256 KiB of UTF-8, as the machine cuts it): a longer answer is cut here too, on a character.
function bounded(text: string): { text: string; cut: boolean } {
  let bytes = 0;
  let end = 0;
  for (const ch of text) {
    const cp = ch.codePointAt(0) ?? 0;
    bytes += cp < 0x80 ? 1 : cp < 0x800 ? 2 : cp < 0x10000 ? 3 : 4;
    if (bytes > MAX_OFFER) return { text: text.slice(0, end), cut: true };
    end += ch.length;
  }
  return { text, cut: false };
}

const shownOf = (answer: LastReplyAnswer): Shown => {
  if ('code' in answer) return { at: 'failed', code: answer.code };
  const fit = bounded(answer.text);
  const text = showableText(fit.text);
  return text === undefined ? { at: 'refused', text: visible(fit.text) } : { at: 'reply', text, cut: answer.cut || fit.cut };
};

// The dialog for "Copy last reply": the window asks the agent's machine when it opens, shows the whole reply with its line count and what
// pasting it into a shell does (step A's card, #1263), and copies only on Copy. One for the window: it is drawn once, over everything.
export function LastReplyDialog({ agents, access }: { agents: readonly AgentTileModel[]; access: LastReplyAccess | undefined }) {
  const asked = useLastReplyAsk();
  const agent = asked === undefined ? undefined : agents.find((a) => a.id === asked);
  const share = useContext(ClipboardShare);
  const [loaded, setLoaded] = useState<{ forAgent: string; shown: Shown }>();
  const shown: Shown = loaded && loaded.forAgent === asked ? loaded.shown : { at: 'loading' };
  const canShare = useMemo(() => !!share && shown.at === 'reply' && fitsClipboardText(shown.text), [share, shown]);
  const [copyFailed, setCopyFailed] = useState(false);
  const gen = useRef(0);
  const open = !!agent && !!access;
  useEffect(() => {
    const mine = ++gen.current;
    setLoaded(undefined);
    setCopyFailed(false);
    if (!open || !agent || !access) return;
    access.read(agent).then(
      (answer) => { if (gen.current === mine) setLoaded({ forAgent: agent.id, shown: shownOf(answer) }); },
      () => { if (gen.current === mine) setLoaded({ forAgent: agent.id, shown: { at: 'failed', code: 'hub.unreachable' } }); },
    );
    return () => { gen.current++; };
  }, [open, asked]); // eslint-disable-line react-hooks/exhaustive-deps -- asked again only for another agent, not for each new view
  // Asked for an agent this window no longer lists (it was forgotten meanwhile): nothing is left to show.
  useEffect(() => { if (asked !== undefined && !agent) lastReplyAsk.cancel(); }, [asked, agent]);
  if (!open || !agent) return null;
  const copy = (text: string) => {
    const mine = gen.current;
    setCopyFailed(false);
    writeClipboardText(text, { from: { source: agent.name, machine: agent.machine } }).then(() => { if (gen.current === mine) lastReplyAsk.cancel(); }, () => { if (gen.current === mine) setCopyFailed(true); });
  };
  const name = visible(agent.name);
  return (
    <Dialog.Root open onOpenChange={(o) => { if (!o) lastReplyAsk.cancel(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-surface-0/70 backdrop-blur-sm" />
        {/* Its keys stay in it: Escape closes this dialog only, and a typed letter is never a window shortcut behind it. */}
        <Dialog.Content data-last-reply aria-describedby={undefined}
          onKeyDown={(e) => { if (e.key === 'Escape' || (!e.ctrlKey && !e.metaKey && !e.altKey && e.key.length === 1)) e.stopPropagation(); }}
          className="@container fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[min(40rem,calc(100vw-2rem))] -translate-x-1/2 -translate-y-1/2 gap-3 overflow-auto rounded-l border border-line bg-surface-raised p-5 max-[13rem]:p-3 text-ink shadow-pop">
          <div className="flex min-w-0 items-start gap-3 @max-[10rem]:flex-col">
            <span aria-hidden className="kit-chip kit-tone-accent"><Icon name="copy" /></span>
            <div className="min-w-0">
              <Dialog.Title className="m-0 break-words text-title font-semibold normal-case tracking-normal text-ink">{t('last-reply-title', { name })}</Dialog.Title>
              {shown.at === 'reply' && <p className="m-0 text-caption"><OfferSize text={shown.text} /></p>}
            </div>
          </div>
          {shown.at === 'loading' && <p role="status" className="m-0 text-muted">{t('last-reply-loading')}</p>}
          {shown.at === 'failed' && <p role="alert" className="m-0 text-muted">{t(lastReplyReasonKey(shown.code), { name })}</p>}
          {shown.at === 'refused' && <>
            <p role="alert" className="m-0 text-danger">{t('last-reply-refused')}</p>
            <pre className="terminal-offer__preview terminal-offer__preview--lines terminal-offer__preview--tall" dir="ltr" tabIndex={0} aria-label={t('last-reply-preview')}>{shown.text}</pre>
          </>}
          {shown.at === 'reply' && <>
            <OfferPreview text={shown.text} label={t('last-reply-preview')} tall />
            {shown.cut && <p className="terminal-offer__warn">{t('last-reply-cut')}</p>}
          </>}
          {copyFailed && <p role="alert" className="m-0 text-danger">{t('last-reply-copy-failed')}</p>}
          <div className="flex flex-wrap justify-end gap-2">
            <Button onClick={() => lastReplyAsk.cancel()}>{t('last-reply-close')}</Button>
            {canShare && shown.at === 'reply' && <Button className="max-md:min-h-[var(--tap)]" onClick={() => {
              if (lastReplyAsk.get() !== agent.id) return;
              if (share?.({ text: shown.text, source: name ? { agent: name } : undefined })) lastReplyAsk.cancel();
            }}>{t('clipboard-window-copy-devices')}</Button>}
            {shown.at === 'reply' && <Button variant="primary" onClick={() => copy(shown.text)}><Icon name="copy" className="size-3.5" />{t('last-reply-copy-button')}</Button>}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
