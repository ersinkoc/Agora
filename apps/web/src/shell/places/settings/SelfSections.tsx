// The Settings sections that need nothing from the window (t-3703, regroup §2): Terminal (moved from a pane's ⋯ menu), Plugins and
// Advanced (with Your packs). Terminal and Advanced read and write this browser's terminal choices (terminal/prefs.ts), so a pane's menu and
// this section always agree.
import { useState, useSyncExternalStore, type ReactNode } from 'react';
import { getLanguage, t } from '../../../i18n';
import { Button, SegmentedControl, SettingRow, Toggle } from '../../../components/kit';
import { SettingsBlock, SettingsCard } from '../../../components/SettingsCard';
import { PluginsDialog } from '../../../plugins/PluginsDialog';
import { SyncedItems } from '../../../themes/SyncPanels';
import { usePlugins } from '../../../plugins/usePlugins';
import { isReadCapability } from '../../../plugins/capabilities';
import { LINE_HEIGHTS, SCROLLBACKS, setTerminalPrefs, terminalPrefs, type TerminalPrefs } from '../../../terminal/prefs';
import type { SettingsSection } from './sections';
import { NotificationsSection } from './NotificationsSection';
import { setShowCommandNames, useShowCommandNames } from '../../../keys/commandNames';

const subscribe = (cb: () => void) => { window.addEventListener('agora-terminal-prefs', cb); return () => window.removeEventListener('agora-terminal-prefs', cb); };
const usePrefs = (): TerminalPrefs => useSyncExternalStore(subscribe, terminalPrefs, terminalPrefs);
const lang = () => getLanguage();

export function TerminalSection() {
  const p = usePrefs();
  const decimal = new Intl.NumberFormat(lang(), { minimumFractionDigits: 1 });
  const whole = new Intl.NumberFormat(lang());
  return (
    <SettingsCard id="terminal" icon="terminal" title={t('shell-settings-terminal')} description={t('shell-settings-terminal-line')}>
      <SettingRow label={t('terminal-line-height')} hint={t('shell-settings-row-height-hint')}>
        {(labelId, hintId) => <SegmentedControl labelledBy={labelId} describedBy={hintId} value={String(p.lineHeight)}
          onChange={(v) => setTerminalPrefs({ lineHeight: Number(v) as TerminalPrefs['lineHeight'] })}
          items={LINE_HEIGHTS.map((h) => ({ value: String(h), label: decimal.format(h) }))} />}
      </SettingRow>
      <SettingRow label={t('terminal-history')} hint={t('shell-settings-history-hint')}>
        {(labelId, hintId) => <SegmentedControl labelledBy={labelId} describedBy={hintId} value={String(p.scrollback)}
          onChange={(v) => setTerminalPrefs({ scrollback: Number(v) as TerminalPrefs['scrollback'] })}
          items={SCROLLBACKS.map((n) => ({ value: String(n), label: whole.format(n) }))} />}
      </SettingRow>
      <SettingRow label={t('terminal-copy-on-select')}>
        {(labelId) => <Toggle labelledBy={labelId} checked={p.copyOnSelect} onChange={(v) => setTerminalPrefs({ copyOnSelect: v })} />}
      </SettingRow>
      <SettingRow label={t('terminal-readable')} hint={t('shell-settings-readable-hint')}>
        {(labelId, hintId) => <Toggle labelledBy={labelId} describedBy={hintId} checked={p.readable} onChange={(v) => setTerminalPrefs({ readable: v })} />}
      </SettingRow>
    </SettingsCard>
  );
}

export function AdvancedSection() {
  const p = usePrefs();
  const showCommandNames = useShowCommandNames();
  return (
    <SettingsCard id="advanced" icon="settings" title={t('shell-settings-advanced')} description={t('shell-settings-advanced-line')}>
      <SettingRow label={t('shell-settings-gpu')} hint={t('shell-settings-gpu-hint')}>
        {(labelId, hintId) => <Toggle labelledBy={labelId} describedBy={hintId} checked={p.gpu} onChange={(v) => setTerminalPrefs({ gpu: v })} />}
      </SettingRow>
      <SettingRow label={t('shell-settings-command-names')} hint={t('shell-settings-command-names-hint')}>
        {(labelId, hintId) => <Toggle labelledBy={labelId} describedBy={hintId} checked={showCommandNames} onChange={setShowCommandNames} />}
      </SettingRow>
      {/* Your packs (regroup §2): the imported theme packs, here and on your devices; nothing is drawn while there are none. */}
      <div className="set-card__block shell-settings__packs"><SyncedItems /></div>
    </SettingsCard>
  );
}

// Plugins (moved from the palette-only dialog): what each added plugin is and may see, one line each; managing them (adding, what each
// may see, the status order, notices) still opens the plugins dialog, until its screens are drawn here.
export function PluginsSection() {
  const { plugins, safe } = usePlugins();
  const [open, setOpen] = useState(false);
  return (
    <SettingsCard id="plugins" icon="puzzle" title={t('shell-settings-plugins')} description={t(safe ? 'plugins-safe' : 'plugins-intro')}
      end={<Button onClick={() => setOpen(true)}>{t('shell-settings-plugins-manage')}</Button>}>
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
export const SELF_SECTIONS: Partial<Record<SettingsSection, () => ReactNode>> = {
  notifications: () => <NotificationsSection />,
  terminal: () => <TerminalSection />,
  plugins: () => <PluginsSection />,
  advanced: () => <AdvancedSection />,
};
