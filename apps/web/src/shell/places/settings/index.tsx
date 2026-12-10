// Settings (t-3703, agent-199's part of the shell; docs/reviews/2026-12-07-settings-regroup.md): the sections in four groups in the
// second area, the chosen section in the main area. The window draws a section (its data lives there, host.settings); without that
// seam the main area leads to today's Settings page.
import { useRef } from 'react';
import { SideHead } from '../../sideHead';
import { t } from '../../../i18n';
import { Icon } from '../../../components/Icon';
import { EmptyState, ListRow } from '../../../components/kit';
import type { Place, PlaceProps } from '../../place';
import './settings.css';
import { FindSettings, revealSetting, useSettingsReveal } from '../../../settings/FindSettings';
import { settingsEntryPath, settingsSearchEntries, settingsSelection } from '../../../settings/search';
import { SELF_SECTIONS } from './SelfSections';
import { SETTINGS_SECTIONS, firstSection, shownGroups, shownSection, type SettingsReach, type SettingsSection } from './sections';

// Without the window's seam, every section that needs nothing from a hub is offered.
const ALONE: SettingsReach = { hub: false, agents: false, shared: false };

/** The section the main area shows: the chosen one while this window offers it, else the first it offers. */
export function chosenSection(item: string | undefined, reach: SettingsReach): SettingsSection {
  const target = settingsSelection(item);
  return target && 'section' in target && shownSection(target.section, reach) ? target.section : firstSection(reach);
}

function SettingsSecond({ nav, host }: PlaceProps) {
  const reach = host.settings?.reach ?? ALONE;
  const here = chosenSection(nav.item, reach);
  const waiting = host.settings?.waiting ?? 0;
  return (<>
    <SideHead labelKey="settings-link" />
    <FindSettings entries={settingsSearchEntries({ reach })} onChoose={(entry) => {
      const path = settingsEntryPath(entry);
      nav.go('settings', path);
      if (nav.item === path && entry.row) revealSetting(document, entry.row);
    }}>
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
    </FindSettings>
  </>);
}

function SettingsMain({ nav, host }: PlaceProps) {
  const reach = host.settings?.reach ?? ALONE;
  const section = chosenSection(nav.item, reach);
  const selected = settingsSelection(nav.item);
  const row = selected && 'section' in selected && selected.section === section ? selected.row : undefined;
  const region = useRef<HTMLDivElement>(null);
  useSettingsReveal(region, row);
  const self = SELF_SECTIONS[section];
  if (self || host.settings) return (
    <div ref={region} tabIndex={-1} className="shell-scroll shell-settings__main" data-settings-section={section}>
      {self ? self(row) : host.settings?.draw(section)}
    </div>
  );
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
