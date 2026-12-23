import { useEffect, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { IS_MAC } from '../keys/strokes';
import { pasteRefused } from '../net/pasteRefused';
import { Icon } from './Icon';

/** How long the words stay; a paste that arrives takes them away at once. */
export const PASTE_REFUSED_FOR = 8000;

/** t-13191: the clipboard could not be read for a Paste from a menu or button: the keys that paste there, in the place and look of the
 *  window's one toast. The focus stays in the field or terminal, since that is where the keys must go. */
export function PasteRefusedNotice({ mac = IS_MAC }: { mac?: boolean }) {
  const refused = useSyncExternalStore(pasteRefused.subscribe, pasteRefused.get);
  useEffect(() => {
    if (!refused) return;
    const timer = setTimeout(pasteRefused.close, PASTE_REFUSED_FOR);
    document.addEventListener('paste', pasteRefused.close, true);
    return () => { clearTimeout(timer); document.removeEventListener('paste', pasteRefused.close, true); };
  }, [refused]);
  if (!refused) return null;
  const keys = mac ? '⌘V' : refused.into === 'terminal' ? 'Ctrl+Shift+V' : 'Ctrl+V';
  return (
    <div role="status" aria-live="polite" data-paste-refused={refused.into} className="updated-notice">
      <Icon name="warn" className="updated-notice__icon" />
      <span className="updated-notice__text">{refused.into === 'touch' ? t('paste-refused-touch') : t('paste-refused-keys', { keys })}</span>
      <button type="button" tabIndex={0} className="ide-iconbtn" aria-label={t('app-updated-close')} title={t('app-updated-close')} onClick={pasteRefused.close}><Icon name="close" /></button>
    </div>
  );
}
