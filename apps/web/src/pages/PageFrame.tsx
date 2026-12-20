import { PublicReach } from '../components/SignedIn';
import { ThemePicker } from '../components/ThemePicker';
import { HeaderLinks } from '../components/HeaderLinks';
import { Icon } from '../components/Icon';
import { createContext, useContext, type ReactNode } from 'react';
import { t } from '../i18n';
import { PhoneMoreLink, usePhone } from '../phone/Phone';
import { WindowHeader } from '../shell/WindowButtons';

// Pages other than the window itself (machines, this device, audit): the same title bar, content in a readable column.
// `plainTitle`: the page draws its own heading (Settings), so the bar's title is not a second one.
// `backLabel`: where Back leads when it is not Home (a Settings section on the phone leads back to Settings' list).
// On a phone the bar is the phone's own (phone.md): Back is an icon a finger can press, named where it leads, and the title has the
// phone's title size, as on every other phone screen. The window's page links are left out there: More reaches each page.
/** S7a (t-11055): the phone's bottom bar, for a page that is a place of it (Machines); none elsewhere. With it the page has no Back. */
export const PageBarContext = createContext<ReactNode>(undefined);

export function PageFrame({ title, onBack, backLabel, children, wide, plainTitle }: { title: string; onBack: () => void; backLabel?: string; children: ReactNode; wide?: boolean; plainTitle?: boolean }) {
  const phone = usePhone();
  const bar = useContext(PageBarContext);
  const placeBar = phone ? bar : undefined;
  const back = backLabel ?? t('focus-back');
  return (
    <div className={`page-frame min-h-screen bg-surface-0${phone ? ' page-frame--phone' : ''}`}>
      {phone ? (
        <WindowHeader className="ide-bar page-frame__phonebar sticky top-0 z-10 border-b">
          {!placeBar && <button type="button" className="phone-iconbtn" onClick={onBack} aria-label={back} title={back}><Icon name="chevron" className="size-5 rotate-180 rtl:rotate-0" /></button>}
          {plainTitle ? <span className="phone-title">{title}</span> : <h1 className="phone-title">{title}</h1>}
          <PublicReach variant="bar" />
          <ThemePicker />
          {placeBar && <PhoneMoreLink />}
        </WindowHeader>
      ) : (
        <WindowHeader className="ide-bar sticky top-0 z-10 h-10 border-b">
          <button type="button" className="ide-row w-auto flex-none text-[0.8125rem] text-muted hover:text-ink" onClick={onBack}><Icon name="chevron" className="size-3.5 rotate-180 rtl:rotate-0" />{back}</button>
          {plainTitle ? <span className="m-0 min-w-0 flex-1 truncate text-[0.8125rem] font-semibold tracking-normal">{title}</span>
            : <h1 className="m-0 min-w-0 flex-1 truncate text-[0.8125rem] font-semibold tracking-normal">{title}</h1>}
          <PublicReach variant="bar" />
          <ThemePicker />
          <HeaderLinks />
        </WindowHeader>
      )}
      <main className={`mx-auto grid gap-4 px-4 py-6 ${wide ? 'max-w-5xl' : 'max-w-3xl'}`}>{children}</main>
      {placeBar && <nav className="phone__bottom page-frame__phonenav" aria-label={t('phone-nav')}>{placeBar}</nav>}
    </div>
  );
}
