import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { offerLines } from './clipboard';

// What floats over the bottom of a terminal, in one column so nothing can lie on another: a clipboard offer, "Jump to latest", and the
// address of the link under the pointer (last, nearest the edge). It never reaches into the text above: the column is only as tall as
// what it holds.
export function TerminalFloat({ atBottom, onJump, offer, onCopy, onIgnore, link }: {
  atBottom: boolean;
  onJump: () => void;
  offer?: string;
  onCopy: () => void;
  onIgnore: () => void;
  link?: string;
}) {
  return (
    <div className="terminal-float">
      {!atBottom && (
        <button type="button" className="terminal-jump" onClick={onJump}>
          <Icon name="chevron" className="size-4 rotate-90" />{t('terminal-jump-bottom')}
        </button>
      )}
      {offer !== undefined && (
        <OfferCard offer={offer} onCopy={onCopy} onIgnore={onIgnore} />
      )}
      {link !== undefined && <p className="terminal-link" dir="ltr">{link}</p>}
    </div>
  );
}

// #1263: an offer of several lines (a whole agent reply) is shown whole in a scrolling preview, with its line count and what a pasted
// line does in a shell; it is copied only on Copy.
function OfferCard({ offer, onCopy, onIgnore }: { offer: string; onCopy: () => void; onIgnore: () => void }) {
  const lines = offerLines(offer);
  return (
    <div className="terminal-offer">
      {/* Only the question is announced: a screen reader would otherwise read out the whole offer, up to 256 KiB. */}
      <p role="status" className="terminal-offer__text">{t('terminal-copy-offer')}{' '}
        <span className="text-muted">{lines > 1 ? t('terminal-copy-offer-size', { lines, count: offer.length }) : t('terminal-copy-offer-length', { count: offer.length })}</span>
      </p>
      <pre className={lines > 1 ? 'terminal-offer__preview terminal-offer__preview--lines' : 'terminal-offer__preview'} dir="ltr" tabIndex={0}
        aria-label={t('terminal-copy-offer-preview')}>{offer}</pre>
      {lines > 1 && <p className="terminal-offer__warn">{t('terminal-copy-offer-lines-warning', { lines })}</p>}
      {/* A last line break is not seen in the preview, and a shell without bracketed paste runs the line at once. */}
      {offer.endsWith('\n') && <p className="terminal-offer__warn">{t('terminal-copy-offer-ends-with-break')}</p>}
      <div className="flex gap-2">
        <button type="button" className="button" onClick={onCopy}>{t('terminal-copy-offer-copy')}</button>
        <button type="button" className="button" onClick={onIgnore}>{t('terminal-copy-offer-ignore')}</button>
      </div>
    </div>
  );
}
