// Settings on the phone: the same sections and groups as the desktop's Settings place
// (docs/reviews/2026-12-09-settings-audit.md §A, t-5516 step 6). `#/device` lists the groups and their sections, full width, one 48 px
// row each, under Find a setting; `#/device/<section>[/<row>]` opens that section as its own screen, with Back to the list. Old
// anchors (`#/device/passkeys`, `#/device/sounds`, …) land on the section that holds them now; `machines` goes to the Machines page.
import { useEffect, useRef, useSyncExternalStore } from 'react';
import { t } from '../i18n';
import { Icon } from '../components/Icon';
import { ListRow } from '../components/kit';
import { PHONE_DETAILS, PHONE_QUERY } from '../phone/nav';
import type { SettingsHost } from '../shell/place';
import { FindSettings, useSettingsReveal } from '../settings/FindSettings';
import { settingsEntryPath, settingsSearchEntries, settingsSelection } from '../settings/search';
import { SELF_SECTIONS, SettingsBody } from '../shell/places/settings/SelfSections';
import { SETTINGS_SECTIONS, shownGroups, shownSection } from '../shell/places/settings/sections';
import { SectionAppliesTo } from '../shell/places/settings/SectionAppliesTo';
import '../shell/places/settings/settings.css';
import { PageFrame } from './PageFrame';

/** What a Settings address asks for: the list, a section (and a row in it), or the Machines page. */
export function settingsScreen(path: string, host: Pick<SettingsHost, 'reach'>): { list: true } | { section: string; row?: string } | { place: 'machines' | 'board' | 'usage' } {
  const target = path ? settingsSelection(path) : undefined;
  if (target && 'place' in target) return target;
  if (!target || !shownSection(target.section, host.reach)) return { list: true };
  return target;
}

export function SettingsScreens({ path, host, go, base = '#/device' }: {
  /** The address after `#/device/`: '' for the list, `terminal`, `terminal/terminal-history`, or an old anchor. */
  path: string;
  host: SettingsHost;
  go: (hash: string) => void;
  base?: string;
}) {
  const screen = settingsScreen(path, host);
  const place = 'place' in screen ? screen.place : undefined;
  // A place Settings points at: Machines is a page of its own; the Board (`#/device/flows`, Settings' Flows row) is the phone's board screen,
  // and without a phone the window (t-11050: the place used to draw nothing, a blank page).
  useEffect(() => {
    if (place === 'machines') window.location.replace('#/machines');
    else if (place === 'usage') window.location.replace(PHONE_DETAILS.usage);
    else if (place === 'board') window.location.replace(isPhone() ? `${PHONE_DETAILS.board}/flow` : '#/');
  }, [place]);
  if ('place' in screen) return null;
  if ('list' in screen) return <SettingsList host={host} go={go} base={base} />;
  return <SettingsSectionScreen key={screen.section} section={screen.section} row={screen.row} host={host} choose={(path) => go(`${base}/${path}`)}
    onBack={() => go(screen.row === 'catalog' || screen.row === 'editor' ? `${base}/${screen.section}` : base)} />;
}

const subscribePhone = (cb: () => void) => { const m = typeof window !== 'undefined' ? window.matchMedia?.(PHONE_QUERY) : undefined; m?.addEventListener?.('change', cb); return () => m?.removeEventListener?.('change', cb); };
const isPhone = () => typeof window !== 'undefined' && !!window.matchMedia?.(PHONE_QUERY)?.matches;

function SettingsList({ host, go, base }: { host: SettingsHost; go: (hash: string) => void; base: string }) {
  const phone = useSyncExternalStore(subscribePhone, isPhone, () => false);
  return (
    <PageFrame title={t('settings-title')} onBack={() => go('#/')} backLabel={phone ? t('phone-back-home') : undefined}>
      <div className="set-screens" data-settings-list="">
        <FindSettings entries={settingsSearchEntries({ reach: host.reach, phone })} onChoose={(entry) => go(`${base}/${settingsEntryPath(entry)}`)}>
          <nav className="set-screens__list" aria-label={t('shell-settings-sections')}>
            {shownGroups(host.reach).map((g) => (
              <div key={g.labelKey} role="group" aria-label={t(g.labelKey)} className="set-screens__group">
                <h2 className="set-screens__title">{t(g.labelKey)}</h2>
                {g.sections.map((s) => (
                  <ListRow key={s.id} leading={<Icon name={s.icon} className="size-4 flex-none text-muted" />} href={`${base}/${s.id}`} label={t(s.labelKey)}
                    meta={<>
                      {s.id === 'devices' && host.waiting > 0 && <span className="shell-settings__waiting">{t('shell-settings-waiting', { count: host.waiting })}</span>}
                      <Icon name="chevron" className="size-3.5 text-muted rtl:-scale-x-100" />
                    </>} />
                ))}
              </div>
            ))}
          </nav>
        </FindSettings>
      </div>
    </PageFrame>
  );
}

function SettingsSectionScreen({ section, row, host, onBack, choose }: { choose: (path: string) => void; section: string; row?: string; host: SettingsHost; onBack: () => void }) {
  const def = SETTINGS_SECTIONS.find((s) => s.id === section);
  const region = useRef<HTMLDivElement>(null);
  useSettingsReveal(region, row);
  return (
    <PageFrame title={def ? t(def.labelKey) : t('settings-title')} onBack={onBack} backLabel={t('settings-title')}>
      <div ref={region} tabIndex={-1} className="set-screens__section shell-settings__main" data-settings-section={section}>
        {def && <SectionAppliesTo section={def.id} />}
        {def && <SettingsBody section={def.id} row={row} host={host} choose={choose} />}
      </div>
    </PageFrame>
  );
}

/** Every section of Settings on one sheet, in its groups (the gallery's `#/gallery/settings[/<section>[/<row>]]`): the review surface for
 *  Settings and its visual-regression baseline, drawn from the same sections as the window. A section in the address is brought into view,
 *  a row in it marked. */
export function SettingsSheet({ path, host, onBack }: { path: string; host: SettingsHost; onBack: () => void }) {
  const screen = settingsScreen(path, host);
  const section = 'section' in screen ? screen.section : undefined;
  const row = 'section' in screen ? screen.row : undefined;
  const region = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (section && !row) region.current?.querySelector(`[data-settings-section="${section}"]`)?.scrollIntoView?.({ block: 'start' });
  }, [section, row]);
  useSettingsReveal(region, row);
  return (
    <PageFrame wide title={t('settings-title')} onBack={onBack}>
      <div ref={region} className="set-sheet" data-settings="">
        {shownGroups(host.reach).map((g) => (
          <section key={g.labelKey} className="set-group" aria-label={t(g.labelKey)}>
            <h2 className="set-group__title">{t(g.labelKey)}</h2>
            {g.sections.map((s) => {
              const self = SELF_SECTIONS[s.id];
              return <div key={s.id} className="set-sheet__section" data-settings-section={s.id}><SectionAppliesTo section={s.id} />{self ? self(s.id === section ? row : undefined) : host.draw(s.id)}</div>;
            })}
          </section>
        ))}
      </div>
    </PageFrame>
  );
}
