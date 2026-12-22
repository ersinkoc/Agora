import type { ReactNode } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { offerLines } from './clipboard';

// What floats over the bottom of a terminal, in one column so nothing can lie on another: a clipboard offer, "Jump to latest", a note
// about a file dropped on it that was not pasted (net/desktopDrop.ts), and the address of the link under the pointer (last, nearest the
// edge). It never reaches into the text above: the column is only as tall as what it holds.
export function TerminalFloat({ atBottom, onJump, offer, onCopy, onShare, onIgnore, link, note, offerCopyFailed, load, onLoad, first }: {
  atBottom: boolean;
  onJump: () => void;
  offer?: string;
  onCopy: () => void;
  onShare?: () => void;
  onIgnore: () => void;
  link?: string;
  note?: string;
  offerCopyFailed?: boolean;
  /** ADR-0100 Amendment B: a reconnect's replay would replace this pane's oldest lines; the person may load it anyway. */
  load?: { given: number; own: number; text: string };
  onLoad?: () => void;
  /** Drawn first in the column (the line about keys that may not have arrived, TypingLost.tsx). */
  first?: ReactNode;
}) {
  return (
    <div className="terminal-float">
      {first}
      {!atBottom && (
        <button type="button" className="terminal-jump" onClick={onJump}>
          <Icon name="chevron" className="size-4 rotate-90" />{t('terminal-jump-bottom')}
        </button>
      )}
      {load !== undefined && onLoad && (
        <p className="terminal-offer m-0 flex flex-wrap items-center gap-2" role="status" data-load-note="">
          <span>{load.text}</span>
          <button type="button" className="button" onClick={onLoad} data-load-missed="">{t('terminal-load-missed-action')}</button>
        </p>
      )}
      {offer !== undefined && (
        <OfferCard offer={offer} onCopy={onCopy} onShare={onShare} onIgnore={onIgnore} copyFailed={offerCopyFailed} />
      )}
      {note !== undefined && <p className="terminal-offer m-0 pointer-events-none" role="status" data-drop-note="">{note}</p>}
      {link !== undefined && <p className="terminal-link" dir="ltr">{link}</p>}
    </div>
  );
}

// #1263: an offer of several lines (a whole agent reply) is shown whole in a scrolling preview, with its line count and what a pasted
// line does in a shell; it is copied only on Copy.
function OfferCard({ offer, onCopy, onShare, onIgnore, copyFailed }: { offer: string; onCopy: () => void; onShare?: () => void; onIgnore: () => void; copyFailed?: boolean }) {
  return (
    <div className="terminal-offer">
      {/* Only the question is announced: a screen reader would otherwise read out the whole offer, up to 256 KiB. */}
      <p role="status" className="terminal-offer__text">{t('terminal-copy-offer')}{' '}<OfferSize text={offer} /></p>
      <OfferPreview text={offer} label={t('terminal-copy-offer-preview')} />
      {copyFailed && <p role="status" className="terminal-offer__warn">{t('last-reply-copy-failed')}</p>}
      <div className="flex flex-wrap gap-2">
        <button type="button" className="button" onClick={onCopy}>{t('terminal-copy-offer-copy')}</button>
        {onShare && <button type="button" className="button max-md:min-h-[var(--tap)]" onClick={onShare}>{t('clipboard-window-copy-devices')}</button>}
        <button type="button" className="button" onClick={onIgnore}>{t('terminal-copy-offer-ignore')}</button>
      </div>
    </div>
  );
}

/** How long a text offered for the clipboard is: its lines and characters, or only its characters for one line. */
export function OfferSize({ text }: { text: string }) {
  const lines = offerLines(text);
  return <span className="text-muted">{lines > 1 ? t('terminal-copy-offer-size', { lines, count: text.length }) : t('terminal-copy-offer-length', { count: text.length })}</span>;
}

/** A text offered for the clipboard, whole, in a scrolling preview that wraps (no line runs out of sight sideways), with what pasting it
 * into a shell does: each line runs, and a last line break runs it at once. The offer card and the last reply (ADR-0150) share it. */
export function OfferPreview({ text, label, tall = false }: { text: string; label: string; tall?: boolean }) {
  const lines = offerLines(text);
  const size = lines > 1 ? ` terminal-offer__preview--lines${tall ? ' terminal-offer__preview--tall' : ''}` : '';
  return <>
    <pre className={`terminal-offer__preview${size}`} dir="ltr" tabIndex={0}
      aria-label={label}>{text}</pre>
    {lines > 1 && <p className="terminal-offer__warn">{t('terminal-copy-offer-lines-warning', { lines })}</p>}
    {/* A last line break is not seen in the preview, and a shell without bracketed paste runs the line at once. */}
    {text.endsWith('\n') && <p className="terminal-offer__warn">{t('terminal-copy-offer-ends-with-break')}</p>}
  </>;
}
