// The second area's head (the maintainer, 2026-12-07): the place's name, its own buttons, and a button that folds the second area away
// (as a click on the current place's icon, or Ctrl+B, does). The shell gives the fold through SideFold.
import { createContext, useContext, type ReactNode } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';

export const SideFold = createContext<(() => void) | undefined>(undefined);

export function SideHead({ labelKey, children }: { labelKey: string; children?: ReactNode }) {
  const fold = useContext(SideFold);
  return <header className="shell-side__head"><h2>{t(labelKey)}</h2>{children}
    {fold && <button type="button" className="ide-iconbtn" data-side-fold onClick={fold} aria-label={t('ide-hide-panel')} title={t('ide-hide-panel')}><Icon name="panelLeft" /></button>}
  </header>;
}
