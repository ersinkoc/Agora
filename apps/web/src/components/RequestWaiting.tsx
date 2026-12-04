import { t } from '../i18n';

// Keep a line reserved while a request is open, so another request arriving or leaving cannot move its answer buttons.
export function RequestWaiting({ count = 0 }: { count?: number }) {
  return (
    <p aria-live="polite" aria-atomic="true" className="m-0 h-4 shrink-0 overflow-hidden whitespace-nowrap text-xs leading-4 text-muted">
      {count > 0 ? t('attention-more', { count }) : <span aria-hidden="true">{'\u00a0'}</span>}
    </p>
  );
}
