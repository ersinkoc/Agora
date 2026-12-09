// ADR-0048 Amendment E (t-4082): the window's minimize, maximize/restore and close at the top bar's end, drawn by the page once the
// Windows desktop app gave it the frame (`useOwnFrame`). The system's sizes and glyphs (46 px wide, Segoe Fluent Icons or MDL2 Assets);
// close turns to the danger colour on hover, as the system's does.
import { useContext, useEffect, useState, type ComponentPropsWithoutRef } from 'react';
import { t } from '../i18n';
import { looksMaximized, WindowFrame, windowAction } from '../net/desktopFrame';

const GLYPH = { minimize: '', maximize: '', restore: '', close: '' } as const;

/** Use a route's existing header as the Windows caption once the app has granted the frame. */
export function WindowHeader({ children, ...props }: ComponentPropsWithoutRef<'header'>) {
  const own = useContext(WindowFrame);
  return <header {...props} data-own-frame={own ? '' : undefined}>{children}{own && <WindowButtons />}</header>;
}

export function WindowFrameStrip() {
  const own = useContext(WindowFrame);
  return own ? <WindowHeader className="ide-bar h-10 border-b" /> : null;
}

export function WindowButtons() {
  const [max, setMax] = useState(() => typeof window !== 'undefined' && looksMaximized(window));
  useEffect(() => {
    const on = () => setMax(looksMaximized(window));
    window.addEventListener('resize', on);
    return () => window.removeEventListener('resize', on);
  }, []);
  const middle = max ? 'restore' : 'maximize';
  const middleLabel = max ? t('shell-window-restore') : t('shell-window-maximize');
  return (
    <div className="shell-window" role="group" aria-label={t('shell-window')}>
      <button type="button" className="shell-window__btn" aria-label={t('shell-window-minimize')} title={t('shell-window-minimize')} onClick={() => windowAction('minimize')}>
        <span aria-hidden>{GLYPH.minimize}</span>
      </button>
      <button type="button" className="shell-window__btn" aria-label={middleLabel} title={middleLabel} onClick={() => windowAction('toggle_maximize')}>
        <span aria-hidden>{GLYPH[middle]}</span>
      </button>
      <button type="button" className="shell-window__btn shell-window__btn--close" aria-label={t('shell-window-close')} title={t('shell-window-close')} onClick={() => windowAction('close')}>
        <span aria-hidden>{GLYPH.close}</span>
      </button>
    </div>
  );
}
