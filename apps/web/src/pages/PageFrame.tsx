import { PublicReach } from '../components/SignedIn';
import { ThemePicker } from '../components/ThemePicker';
import { HeaderLinks } from '../components/HeaderLinks';
import { Icon } from '../components/Icon';
import { type ReactNode } from 'react';
import { t } from '../i18n';
import { WindowHeader } from '../shell/WindowButtons';

// Pages other than the window itself (machines, this device, audit): the same title bar, content in a readable column.
// `plainTitle`: the page draws its own heading (Settings), so the bar's title is not a second one.
// `backLabel`: where Back leads when it is not Home (a Settings section on the phone leads back to Settings' list).
export function PageFrame({ title, onBack, backLabel, children, wide, plainTitle }: { title: string; onBack: () => void; backLabel?: string; children: ReactNode; wide?: boolean; plainTitle?: boolean }) {
  return (
    <div className="page-frame min-h-screen bg-surface-0">
      <WindowHeader className="ide-bar sticky top-0 z-10 h-10 border-b">
        <button type="button" className="ide-row w-auto flex-none text-[0.8125rem] text-muted hover:text-ink" onClick={onBack}><Icon name="chevron" className="size-3.5 rotate-180 rtl:rotate-0" />{backLabel ?? t('focus-back')}</button>
        {plainTitle ? <span className="m-0 min-w-0 flex-1 truncate text-[0.8125rem] font-semibold tracking-normal">{title}</span>
          : <h1 className="m-0 min-w-0 flex-1 truncate text-[0.8125rem] font-semibold tracking-normal">{title}</h1>}
        <PublicReach variant="bar" />
        <ThemePicker />
        <HeaderLinks />
      </WindowHeader>
      <main className={`mx-auto grid gap-4 px-4 py-6 ${wide ? 'max-w-5xl' : 'max-w-3xl'}`}>{children}</main>
    </div>
  );
}
