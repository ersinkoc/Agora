import { useLayoutEffect, useRef, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { BAR_KEYS, type BarKey } from './keys';

// A touch screen (a phone or a tablet): its keyboard has no Esc, Tab, Ctrl or arrows, so terminals get the key bar.
const TOUCH = '(pointer: coarse)';
const subscribeTouch = (cb: () => void) => { const m = typeof window !== 'undefined' ? window.matchMedia?.(TOUCH) : undefined; m?.addEventListener?.('change', cb); return () => m?.removeEventListener?.('change', cb); };
const isTouch = () => typeof window !== 'undefined' && !!window.matchMedia?.(TOUCH).matches;
export const useTouch = () => useSyncExternalStore(subscribeTouch, isTouch, () => false);

const ROTATE: Partial<Record<BarKey, string>> = { left: 'rotate-180', up: '-rotate-90', down: 'rotate-90', right: '' };
const LABEL: Record<BarKey, string> = { esc: 'key-esc', tab: 'key-tab', up: 'key-up', down: 'key-down', left: 'key-left', right: 'key-right' };

// Pressing a key must not take the focus from the terminal, or the touch keyboard closes: the press is cancelled and the click acts.
const keep = (e: { preventDefault(): void }) => e.preventDefault();

// ADR-0067 rung 2: Esc, Tab, a Ctrl that applies to the next key, the arrows and paste, under the terminal on a touch screen.
export function KeyBar({ ctrl, onKey, onCtrl, onPaste }: { ctrl: boolean; onKey: (k: BarKey) => void; onCtrl: () => void; onPaste?: () => void }) {
  const bar = useRef<HTMLDivElement>(null);
  // t-11071: the keys take two rows (Esc, Tab, Ctrl and Paste over the arrows) when one row of finger-wide keys does not fit, as on a
  // 320 px phone or at 360 px with a long Paste word. Measured in one row on every render and resize (a language changes the words,
  // the UI font arrives late), never in a render: the attribute is the bar's own, React does not manage it.
  useLayoutEffect(() => {
    const el = bar.current;
    if (!el) return;
    const fit = () => {
      el.dataset.rows = '1';
      el.dataset.rows = el.scrollWidth > el.clientWidth + 1 ? '2' : '1';
    };
    fit();
    const seen = typeof ResizeObserver === 'undefined' ? undefined : new ResizeObserver(fit);
    seen?.observe(el);
    let live = true;
    void document.fonts?.ready.then(() => { if (live) fit(); });
    return () => { live = false; seen?.disconnect(); };
  });
  return (
    <div ref={bar} role="toolbar" aria-label={t('key-bar')} dir="ltr" className="key-bar quiet-scroll">
      {BAR_KEYS.slice(0, 2).map((k) => <button key={k} type="button" className="key-bar__key" onPointerDown={keep} onMouseDown={keep} onClick={() => onKey(k)}>{t(LABEL[k])}</button>)}
      <button type="button" className="key-bar__key" aria-pressed={ctrl} onPointerDown={keep} onMouseDown={keep} onClick={onCtrl}>{t('key-ctrl')}</button>
      {BAR_KEYS.slice(2).map((k) => <button key={k} type="button" className="key-bar__key" aria-label={t(LABEL[k])} title={t(LABEL[k])} onPointerDown={keep} onMouseDown={keep} onClick={() => onKey(k)}><Icon name="chevron" className={`size-4 ${ROTATE[k] ?? ''}`} /></button>)}
      {onPaste && <button type="button" className="key-bar__key key-bar__key--word" onPointerDown={keep} onMouseDown={keep} onClick={onPaste}>{t('key-paste')}</button>}
    </div>
  );
}
