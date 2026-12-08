// Settings (t-3703, agent-199's part of the shell; docs/reviews/2026-12-07-settings-regroup.md): the sections in four groups in the
// second area, the chosen section in the main area. The window draws a section (its data lives there, host.settings); without that
// seam the main area leads to today's Settings page.
import { SideHead } from '../../sideHead';
import { t } from '../../../i18n';
import { Icon } from '../../../components/Icon';
import { EmptyState, ListRow } from '../../../components/kit';
import type { Place, PlaceProps } from '../../place';
import './settings.css';
import { SELF_SECTIONS } from './SelfSections';
import { SETTINGS_SECTIONS, firstSection, settingsTarget, shownGroups, shownSection, type SettingsReach, type SettingsSection } from './sections';

// Without the window's seam, every section that needs nothing from a hub is offered.
const ALONE: SettingsReach = { hub: false, agents: false, shared: false };

/** The section the main area shows: the chosen one while this window offers it, else the first it offers. */
export function chosenSection(item: string | undefined, reach: SettingsReach): SettingsSection {
  const target = settingsTarget(item);
  return target && 'section' in target && shownSection(target.section, reach) ? target.section : firstSection(reach);
}

function SettingsSecond({ nav, host }: PlaceProps) {
  const reach = host.settings?.reach ?? ALONE;
  const here = chosenSection(nav.item, reach);
  const waiting = host.settings?.waiting ?? 0;
  return (<>
    <SideHead labelKey="settings-link" />
    <nav className="shell-list" aria-label={t('shell-settings-sections')}>
      {shownGroups(reach).map((g, i) => (
        <div key={g.labelKey ?? `gap-${i}`} role="group" aria-label={g.labelKey ? t(g.labelKey) : undefined} className="shell-settings__group">
          {g.labelKey ? <div className="shell-group"><span>{t(g.labelKey)}</span></div> : <div className="shell-settings__gap" aria-hidden />}
          {g.sections.map((s) => (
            <ListRow key={s.id} current={s.id === here} onClick={() => nav.go('settings', s.id)} label={t(s.labelKey)}
              meta={s.id === 'devices' && waiting > 0 ? <span className="shell-settings__waiting">{t('shell-settings-waiting', { count: waiting })}</span> : undefined} />
          ))}
        </div>
      ))}
    </nav>
  </>);
}

function SettingsMain({ nav, host }: PlaceProps) {
  const reach = host.settings?.reach ?? ALONE;
  const section = chosenSection(nav.item, reach);
  const self = SELF_SECTIONS[section];
  if (self) return <div className="shell-scroll shell-settings__main" data-settings-section={section}>{self()}</div>;
  if (host.settings) return <div className="shell-scroll shell-settings__main" data-settings-section={section}>{host.settings.draw(section)}</div>;
  const def = SETTINGS_SECTIONS.find((s) => s.id === section);
  return <EmptyState icon="settings" title={def ? t(def.labelKey) : t('settings-link')}
    line={<a href={`#/device/${section}`}><Icon name="settings" className="size-3.5" />{t('shell-settings-open-page')}</a>} />;
}

export const settingsPlace: Place = {
  id: 'settings',
  icon: 'settings',
  labelKey: 'settings-link',
  foot: true,
  // The crumb names the section the main area shows (t-4268, the t-4232 gap audit): the chosen one, also the first when none was chosen.
  trail: ({ nav, host }) => {
    const section = chosenSection(nav.item, host.settings?.reach ?? ALONE);
    const def = SETTINGS_SECTIONS.find((s) => s.id === section);
    return def ? [{ label: t(def.labelKey) }] : [];
  },
  Second: SettingsSecond,
  Main: SettingsMain,
};
