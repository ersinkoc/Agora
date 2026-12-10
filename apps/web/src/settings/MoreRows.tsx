// A section's rare rows, folded under More at its end (docs/reviews/2026-12-09-settings-audit.md §G): the common rows stay open, the rest
// wait one click away. A fold never hides a change: it opens by itself while a row inside differs from its default, and Find a setting
// opens it to mark a row inside (revealSetting).
import { useEffect, useState, type ReactNode } from 'react';
import { Icon } from '../components/Icon';
import { t } from '../i18n';

export function MoreRows({ changed = false, children }: { changed?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(changed);
  useEffect(() => { if (changed) setOpen(true); }, [changed]);
  return (
    <details className="settings-more" data-settings-more="" open={open} onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className="settings-more__head"><Icon name="chevron" className="settings-more__chev size-3.5" />{t('settings-more')}</summary>
      <div className="settings-more__rows">{children}</div>
    </details>
  );
}
