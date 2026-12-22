import { useEffect, useState } from 'react';
import { t } from '../i18n';

/** The link's state as the shell's top bar says it: down (`connecting`, `offline`), or live and behind what the hub sends (t-5406). */
export type LinkChipState = 'connecting' | 'offline' | 'behind';

const WORDS: Record<LinkChipState, { short: string; sentence: string }> = {
  connecting: { short: 'shell-link-connecting', sentence: 'link-connecting' },
  offline: { short: 'shell-link-offline', sentence: 'link-offline' },
  behind: { short: 'shell-link-behind', sentence: 'link-behind' },
};

/** Keep the live region mounted before the loss. Retrying alternates between connecting and offline,
 *  so only a live connection can end the announcement and arm it for the next loss. */
export function LinkNotice({ state }: { state: 'live' | 'offline' | 'connecting' }) {
  const [lost, setLost] = useState(false);
  useEffect(() => {
    if (state !== 'connecting') setLost(state === 'offline');
  }, [state]);
  return <div className="sr-only" aria-live="polite" aria-atomic="true" data-link-notice="">
    {lost && <span>{t('link-offline')}</span>}
  </div>;
}

/** t-4151 (shell-chrome.md, top bar item 3): one short word, its sentence as the tooltip, so the bar never wraps; a dot at fold 3. */
export function LinkChip({ state }: { state: LinkChipState }) {
  const w = WORDS[state];
  return (
    <span role={state === 'behind' ? 'status' : undefined} className="ide-chip whitespace-nowrap" data-link-state={state} title={t(w.sentence)}>
      <span aria-hidden className="shell-top__dot" /><span aria-hidden className="shell-top__label">{t(w.short)}</span><span className="sr-only">{t(w.sentence)}</span>
    </span>
  );
}
