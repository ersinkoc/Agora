import { useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { isMachinesHash, isSettingsHash } from '../net/paletteExtras';
import { requestOffice, requestPanel } from '../layout/requests';
import { usePhone } from '../phone/Phone';
import { Icon, type IconName } from './Icon';

// The places of the title bar's right side, as icons beside Lock: the map's 3D Office (the fleet at work, ADR-0129), Settings (this device
// and the person's machines' trust) and Machines (what runs where). The page that is open is marked with `aria-current` and the accent
// colour.
const LINKS: { icon: IconName; href: string; label: string; here: (hash: string) => boolean; place: 'settings' | 'machines' }[] = [
  { icon: 'settings', href: '#/device', label: 'settings-link', here: isSettingsHash, place: 'settings' },
  { icon: 'stack', href: '#/machines', label: 'machines-link', here: isMachinesHash, place: 'machines' },
];

/** The window shell's own places for these links (t-3974): the map opens the Office place, Settings and Machines theirs. */
export interface HeaderPlaces { at: string; go: (place: 'office' | 'settings' | 'machines') => void }

const subscribe = (cb: () => void) => { window.addEventListener('hashchange', cb); return () => window.removeEventListener('hashchange', cb); };

// The map is a panel of the window, not a page: from another page the window comes back first, and the request waits for it. The map
// then shows its 3D Office over the whole window; "Back to the window" (or Esc) leaves the map in its pane, the layout as it was.
export function openOffice() {
  if (!['', '#/', '#/demo'].includes(window.location.hash)) window.location.hash = '#/';
  requestOffice();
  requestPanel('map');
}

// `hash`: the page's own, when it knows it; else the address bar is followed (and nothing is marked while rendering on a server).
export function HeaderLinks({ hash, places }: { hash?: string; places?: HeaderPlaces }) {
  const own = useSyncExternalStore(subscribe, () => window.location.hash, () => '');
  const now = hash ?? own;
  // A phone has no panes for the map (its window is one view at a time): no button there.
  const phone = usePhone();
  if (places) {
    const mark = (place: string) => (places.at === place ? { className: 'ide-iconbtn text-accent', 'aria-current': 'page' as const } : { className: 'ide-iconbtn' });
    return <nav aria-label={t('header-links')} className="flex flex-none items-center gap-0.5">
      <button type="button" {...mark('office')} onClick={() => places.go('office')} aria-label={t('map-link')} title={t('map-link')}><Icon name="map" /></button>
      {LINKS.map((l) => <button key={l.place} type="button" {...mark(l.place)} onClick={() => places.go(l.place)} aria-label={t(l.label)} title={t(l.label)}><Icon name={l.icon} /></button>)}
    </nav>;
  }
  return <nav aria-label={t('header-links')} className="flex flex-none items-center gap-0.5">
    {!phone && <button type="button" className="ide-iconbtn" onClick={openOffice} aria-label={t('map-link')} title={t('map-link')}><Icon name="map" /></button>}
    {LINKS.map((l) => {
      const here = l.here(now);
      return <a key={l.href} href={l.href} className={`ide-iconbtn${here ? ' text-accent' : ''}`} aria-current={here ? 'page' : undefined} aria-label={t(l.label)} title={t(l.label)}><Icon name={l.icon} /></a>;
    })}
  </nav>;
}
