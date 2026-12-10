import { useState, useSyncExternalStore } from 'react';
import { Icon, type IconName } from '../components/Icon';
import { LanguageControl } from '../components/LanguagePicker';
import { Button, SegmentedControl, SettingRow } from '../components/kit';
import { SettingsCard } from '../components/SettingsCard';
import { chooseLanguage, getLanguagePreference, subscribeLanguage, t } from '../i18n';
import { themeName } from '../themes/messages';
import { type Mode, themeStore } from '../themes/store';
import { themeSync } from '../themes/sync';
import { ThemeSyncRow, useThemeSyncSetting } from '../themes/SyncPanels';
import { MoreRows } from './MoreRows';
import { PreferenceRow, ResetSection } from './PreferenceRow';
import { bindSetting, SETTINGS } from './register';

const THEME_MODES: { id: Mode; icon: IconName; label: string; title: string }[] = [
  { id: 'system', icon: 'monitor', label: 'theme-system-short', title: 'theme-system' },
  { id: 'dark', icon: 'moon', label: 'theme-dark', title: 'theme-dark' },
  { id: 'light', icon: 'sun', label: 'theme-light', title: 'theme-light' },
];

export function AppearanceSettings({ onTheme }: { onTheme?: () => void }) {
  const theme = useSyncExternalStore(themeStore.subscribe, themeStore.state, themeStore.state);
  const language = useSyncExternalStore(subscribeLanguage, getLanguagePreference, getLanguagePreference);
  const [unsaved, setUnsaved] = useState(false);
  const colorScheme = bindSetting(SETTINGS.colorScheme, theme.mode);
  const languageSetting = bindSetting(SETTINGS.language, { value: language, write: (value) => setUnsaved(!chooseLanguage(value)) });
  const sync = useThemeSyncSetting(themeSync);

  return (
    <SettingsCard id="appearance" icon="palette" title={t('device-appearance')}
      description={t('device-appearance-intro', { name: themeName(themeStore.active()) })}
      end={<ResetSection settings={[colorScheme, languageSetting, sync.setting]} />}>
      <PreferenceRow setting={colorScheme}>
        {(labelId) => <SegmentedControl labelledBy={labelId} value={colorScheme.value} onChange={colorScheme.write}
          items={THEME_MODES.map((c) => ({ value: c.id, label: t(c.label), title: t(c.title), icon: <Icon name={c.icon} className="size-3.5" /> }))} />}
      </PreferenceRow>
      <PreferenceRow setting={languageSetting}>
        {() => <LanguageControl compact preference={languageSetting.value} unsaved={unsaved} onChoose={languageSetting.write} />}
      </PreferenceRow>
      {/* Rare rows (audit §G): editing the theme, the gallery and theme sync wait under More. */}
      <MoreRows changed={sync.setting.changed}>
        {onTheme && <SettingRow label={t('settings-theme-more')} hint={t('settings-theme-more-hint')}>
          {() => <>
            <Button variant="ghost" size="sm" onClick={onTheme}>{t('theme-edit')}</Button>
            <a className="kit-btn kit-btn--ghost kit-btn--sm" href="#/catalog" data-gallery-link="">{t('catalog-gallery-open')}</a>
          </>}
        </SettingRow>}
        <ThemeSyncRow {...sync} />
      </MoreRows>
    </SettingsCard>
  );
}
