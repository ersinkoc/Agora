import { useEffect, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { savedFile } from '../net/desktopSaved';
import { visible } from '../net/hidden';
import { Icon } from './Icon';

/** How long "Saved" stays. A file that could not be saved stays said until closed. */
export const SAVED_FOR = 8000;

/** t-13191: where a file the desktop app saved went, or that it was not saved, in the place and look of the window's one toast. The focus
 *  stays where it is: the person asked for a file, not for a notice. */
export function SavedNotice() {
  const saved = useSyncExternalStore(savedFile.subscribe, savedFile.get);
  useEffect(() => {
    if (!saved?.ok) return;
    const timer = setTimeout(savedFile.close, SAVED_FOR);
    return () => clearTimeout(timer);
  }, [saved]);
  if (!saved) return null;
  const words = { name: visible(saved.name), folder: visible(saved.folder) };
  return (
    <div role="status" aria-live="polite" data-saved-notice={saved.ok ? 'saved' : 'failed'} className="updated-notice">
      <Icon name={saved.ok ? 'download' : 'warn'} className="updated-notice__icon" />
      <span className="updated-notice__text break-words">{t(saved.ok ? 'file-saved' : 'file-not-saved', words)}</span>
      <button type="button" tabIndex={0} className="ide-iconbtn" aria-label={t('app-updated-close')} title={t('app-updated-close')} onClick={savedFile.close}><Icon name="close" /></button>
    </div>
  );
}
