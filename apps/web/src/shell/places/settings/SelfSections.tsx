// The Settings sections that need nothing from the window (t-3703, regroup §2): Terminal (moved from a pane's ⋯ menu), Plugins and
// Advanced (with Your packs). Terminal and Advanced read and write this browser's terminal choices (terminal/prefs.ts), so a pane's menu and
// this section always agree.
import { useState, useSyncExternalStore, type ReactNode } from 'react';
import { getLanguage, t } from '../../../i18n';
import { Button, SegmentedControl, Toggle } from '../../../components/kit';
import { SettingsBlock, SettingsCard, SettingsHeading } from '../../../components/SettingsCard';
import { CatalogGallery, ThemeEditor } from '../../../settings/DeferredSettings';
import type { SettingsHost } from '../../place';
import { PluginsDialog } from '../../../plugins/PluginsDialog';
import { SyncedItems } from '../../../themes/SyncPanels';
import { usePlugins } from '../../../plugins/usePlugins';
import { isReadCapability } from '../../../plugins/capabilities';
import { LINE_HEIGHTS, SCROLLBACKS, TERMINAL_COLOURS, terminalPrefs, type TerminalPrefs } from '../../../terminal/prefs';
import { SETTINGS_SECTIONS, type SettingsSection } from './sections';
import { NotificationsSection } from './NotificationsSection';
import { PreferenceRow, ResetSection } from '../../../settings/PreferenceRow';
import { MoreRows } from '../../../settings/MoreRows';
import { SettingsFile } from '../../../settings/SettingsFile';
import { bindSetting, SETTINGS } from '../../../settings/register';
import { setShowCommandNames, useShowCommandNames } from '../../../keys/commandNames';

const subscribe = (cb: () => void) => { window.addEventListener('agora-terminal-prefs', cb); return () => window.removeEventListener('agora-terminal-prefs', cb); };
const usePrefs = (): TerminalPrefs => useSyncExternalStore(subscribe, terminalPrefs, terminalPrefs);
const lang = () => getLanguage();

export function TerminalSection() {
  const p = usePrefs();
  const decimal = new Intl.NumberFormat(lang(), { minimumFractionDigits: 1 });
  const whole = new Intl.NumberFormat(lang());
  const colours = bindSetting(SETTINGS.terminalColours, p);
  const lineHeight = bindSetting(SETTINGS.lineHeight, p);
  const scrollback = bindSetting(SETTINGS.scrollback, p);
  const copyOnSelect = bindSetting(SETTINGS.copyOnSelect, p);
  const readable = bindSetting(SETTINGS.readable, p);
  return (
    <SettingsCard id="terminal" icon="terminal" title={t('shell-settings-terminal')} description={t('shell-settings-terminal-line')}
      end={<ResetSection settings={[colours, lineHeight, scrollback, copyOnSelect, readable]} />}>
      <PreferenceRow setting={colours}>
        {(labelId, hintId) => <SegmentedControl labelledBy={labelId} describedBy={hintId} value={colours.value} onChange={colours.write}
          items={TERMINAL_COLOURS.map((c) => ({ value: c, label: t(`terminal-colours-${c}`) }))} />}
      </PreferenceRow>
      <PreferenceRow setting={lineHeight}>
        {(labelId, hintId) => <SegmentedControl labelledBy={labelId} describedBy={hintId} value={String(lineHeight.value)}
          onChange={(v) => lineHeight.write(Number(v) as TerminalPrefs['lineHeight'])}
          items={LINE_HEIGHTS.map((h) => ({ value: String(h), label: decimal.format(h) }))} />}
      </PreferenceRow>
      <PreferenceRow setting={copyOnSelect}>
        {(labelId) => <Toggle labelledBy={labelId} checked={copyOnSelect.value} onChange={copyOnSelect.write} />}
      </PreferenceRow>
      {/* Rare rows (audit §G): lines of history and readable colours wait under More. */}
      <MoreRows changed={scrollback.changed || readable.changed}>
        <PreferenceRow setting={scrollback}>
          {(labelId, hintId) => <SegmentedControl labelledBy={labelId} describedBy={hintId} value={String(scrollback.value)}
            onChange={(v) => scrollback.write(Number(v) as TerminalPrefs['scrollback'])}
            items={SCROLLBACKS.map((n) => ({ value: String(n), label: whole.format(n) }))} />}
        </PreferenceRow>
        <PreferenceRow setting={readable}>
          {(labelId, hintId) => <Toggle labelledBy={labelId} describedBy={hintId} checked={readable.value} onChange={readable.write} />}
        </PreferenceRow>
      </MoreRows>
    </SettingsCard>
  );
}

export function AdvancedSection() {
  const p = usePrefs();
  const showCommandNames = useShowCommandNames();
  const gpu = bindSetting(SETTINGS.gpu, p);
  const names = bindSetting(SETTINGS.commandNames, { value: showCommandNames, write: setShowCommandNames });
  return (
    <SettingsCard id="advanced" icon="settings" title={t('shell-settings-advanced')} description={t('shell-settings-advanced-line')}
      end={<ResetSection settings={[gpu, names]} />}>
      <PreferenceRow setting={gpu}>
        {(labelId, hintId) => <Toggle labelledBy={labelId} describedBy={hintId} checked={gpu.value} onChange={gpu.write} />}
      </PreferenceRow>
      <PreferenceRow setting={names}>
        {(labelId, hintId) => <Toggle labelledBy={labelId} describedBy={hintId} checked={names.value} onChange={names.write} />}
      </PreferenceRow>
      {/* t-5516 step 8: everything above in Settings that this browser keeps, to a file and back. */}
      <SettingsFile />
      {/* Your packs (regroup §2): the imported theme packs, here and on your devices; nothing is drawn while there are none. */}
      <div className="set-card__block shell-settings__packs"><SyncedItems /></div>
    </SettingsCard>
  );
}

// Plugins (moved from the palette-only dialog): what each added plugin is and may see, one line each; managing them (adding, what each
// may see, the status order, notices) still opens the plugins dialog, until its screens are drawn here.
export function PluginsSection() {
  const { plugins, safe, catalog } = usePlugins();
  const [open, setOpen] = useState(false);
  return (
    <SettingsCard id="plugins" icon="puzzle" title={t('shell-settings-plugins')} description={t(safe ? 'plugins-safe' : 'plugins-intro')}
      end={<>
        {!safe && catalog?.on && <a className="kit-btn kit-btn--ghost kit-btn--sm" href="#/catalog/plugins" data-gallery-link="">{t('catalog-gallery-open')}</a>}
        <Button onClick={() => setOpen(true)}>{t('shell-settings-plugins-manage')}</Button>
      </>}>
      {plugins.length === 0
        ? <SettingsBlock><p className="muted m-0">{t('shell-settings-plugins-none')}</p></SettingsBlock>
        : <ul className="set-list">{plugins.map((p) => (
          <li key={p.plugin.manifest.id} className="set-item" data-plugin-row={p.plugin.manifest.id}>
            <span className="set-item__main">
              <span className="set-item__name"><bdi>{p.plugin.manifest.name}</bdi></span>
              <span className="set-item__meta"><span>{p.plugin.manifest.version}</span>
                <span>{p.state === 'new' ? t('plugin-not-shown') : p.state === 'held' ? t('plugin-held') : t('plugin-sees', { count: p.granted.filter(isReadCapability).length })}</span></span>
            </span>
          </li>
        ))}</ul>}
      {open && <PluginsDialog onClose={() => setOpen(false)} />}
    </SettingsCard>
  );
}

/** The sections this folder draws itself; the window draws the rest (host.settings). */
export const SELF_SECTIONS: Partial<Record<SettingsSection, (row?: string) => ReactNode>> = {
  notifications: (row) => <NotificationsSection selectedRow={row} />,
  terminal: () => <TerminalSection />,
  plugins: () => <PluginsSection />,
  advanced: () => <AdvancedSection />,
};

/** A catalog or the theme editor is a detail of its section, with the same Back destination on both layouts. */
export function SettingsBody({ section, row, host, choose }: {
  section: SettingsSection;
  row?: string;
  host?: SettingsHost;
  choose: (path: string) => void;
}) {
  if (row === 'catalog' && (section === 'appearance' || section === 'plugins')) {
    return <CatalogGallery tab={section === 'plugins' ? 'plugins' : 'themes'}
      onTab={(tab) => choose(tab === 'plugins' ? 'plugins/catalog' : 'appearance/catalog')} />;
  }
  if (row === 'editor' && section === 'appearance') return <>
    <Button variant="ghost" size="sm" onClick={() => choose('appearance')}>{t('catalog-gallery-back')}</Button>
    <ThemeEditor />
  </>;
  const self = SELF_SECTIONS[section];
  const def = SETTINGS_SECTIONS.find((s) => s.id === section);
  return <SettingsHeading.Provider value={def && t(def.labelKey)}>
    {self ? self(row) : host?.draw(section)}
  </SettingsHeading.Provider>;
}
