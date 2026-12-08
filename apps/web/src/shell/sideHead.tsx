// The second area's head (the maintainer, 2026-12-07, with the resizable area): its own buttons, and a button that folds the second area
// away (as a click on the current place's icon, or Ctrl+B, does). The shell gives the fold through SideFold.
// t-4268 (the t-4232 gap audit, item 10; notes-199.md): beside the labelled icon bar the head has no title, since the place's name is under
// its icon and in the crumb; with icons only (also in a window under 640 px high), the title names the place at once. The area is named either way (Shell's `aside`).
import { createContext, useContext, type ReactNode } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { barWidth, useBarVariant, useWindowHeight } from './nav';

export const SideFold = createContext<(() => void) | undefined>(undefined);

export function SideHead({ labelKey, children }: { labelKey: string; children?: ReactNode }) {
  const fold = useContext(SideFold);
  // The bar shows no labels with icons only, and in a window under 640 px high (shell.css, nav.ts `barWidth`): the title names the place.
  const titled = barWidth(useBarVariant(), useWindowHeight()) < 76;
  if (!titled && !children && !fold) return null;
  return <header className="shell-side__head">{titled && <h2>{t(labelKey)}</h2>}{children}
    {fold && <button type="button" className="ide-iconbtn" data-side-fold onClick={fold} aria-label={t('ide-hide-panel')} title={t('ide-hide-panel')}><Icon name="panelLeft" /></button>}
  </header>;
}
