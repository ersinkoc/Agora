import { useEffect, useRef, useSyncExternalStore, type KeyboardEvent } from 'react';
import { t } from '../i18n';
import { copyRefused } from '../net/copyRefused';
import { visible } from '../net/hidden';
import { Icon } from './Icon';

/** t-6414: the browser refused a copy chosen from a menu or the palette. It is said the way the agent's page says it, with the text to
 * select by hand, in the place and look of the window's one toast (UpdatedNotice). It stays until closed: the text is there to be
 * copied. The copy was the person's own act, so the focus moves to the text, already selected (Ctrl+C copies it, which a browser
 * allows where a script's copy was refused), and Tab reaches Close next, even with a terminal (which keeps Tab) before it. Escape or
 * Close takes it away and gives the focus back to where it was. */
export function CopyRefusedNotice() {
  const text = useSyncExternalStore(copyRefused.subscribe, copyRefused.get);
  const code = useRef<HTMLElement>(null);
  const back = useRef<HTMLElement | null>(null);
  useEffect(() => {
    const el = code.current;
    if (text === undefined || !el) return;
    if (!el.closest('[data-copy-refused]')?.contains(document.activeElement)) back.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    el.focus({ preventScroll: true });
    const range = document.createRange();
    range.selectNodeContents(el);
    const selection = document.getSelection();
    selection?.removeAllRanges();
    selection?.addRange(range);
  }, [text]);
  if (text === undefined) return null;
  const close = () => {
    copyRefused.close();
    const to = back.current;
    back.current = null;
    if (to?.isConnected) to.focus({ preventScroll: true });
  };
  const onKeyDown = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.stopPropagation(); close(); } };
  return (
    <div role="status" aria-live="polite" data-copy-refused="" className="updated-notice" onKeyDown={onKeyDown}>
      <Icon name="copy" className="updated-notice__icon" />
      <span className="updated-notice__text grid gap-1">
        <span>{t('last-reply-copy-failed')}</span>
        <code ref={code} tabIndex={-1} dir="ltr" className="select-all break-all text-xs outline-none">{visible(text)}</code>
      </span>
      <button type="button" className="ide-iconbtn" aria-label={t('app-updated-close')} title={t('app-updated-close')} onClick={close}><Icon name="close" /></button>
    </div>
  );
}
