import { useContext, useState, useSyncExternalStore } from 'react';
import { Icon, type IconName } from '../components/Icon';
import { OpenCardDesigns } from '../components/CardDesigns';
import { THEME_DESIGN, useCards } from '../components/cardLayouts';
import { visible } from '../net/hidden';
import { LanguageControl } from '../components/LanguagePicker';
import { Button, SegmentedControl, SettingRow, Toggle } from '../components/kit';
import { saveBarVariant, useBarVariant } from '../shell/nav';
import { PHONE_QUERY } from '../phone/nav';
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

const subscribePhone = (cb: () => void) => { const m = typeof window !== 'undefined' ? window.matchMedia?.(PHONE_QUERY) : undefined; m?.addEventListener?.('change', cb); return () => m?.removeEventListener?.('change', cb); };
const isPhone = () => typeof window !== 'undefined' && !!window.matchMedia?.(PHONE_QUERY)?.matches;

export function AppearanceSettings({ onTheme }: { onTheme?: () => void }) {
  const openCards = useContext(OpenCardDesigns);
  const cards = useCards();
  const design = cards.custom.find(c => c.id === cards.selected);
  const name = design ? visible(design.name) : cards.selected === 'classic' ? t('cards-classic')
    : cards.selected === THEME_DESIGN ? t('cards-theme') : t(`cards-preset-${cards.selected}`);
  const theme = useSyncExternalStore(themeStore.subscribe, themeStore.state, themeStore.state);
  const language = useSyncExternalStore(subscribeLanguage, getLanguagePreference, getLanguagePreference);
  const [unsaved, setUnsaved] = useState(false);
  const colorScheme = bindSetting(SETTINGS.colorScheme, theme.mode);
  const languageSetting = bindSetting(SETTINGS.language, { value: language, write: (value) => setUnsaved(!chooseLanguage(value)) });
  const sync = useThemeSyncSetting(themeSync);
  const phone = useSyncExternalStore(subscribePhone, isPhone, () => false); // the phone's frame has no places bar
  const placeNames = bindSetting(SETTINGS.placeNames, { value: useBarVariant() === 'labels', write: (on: boolean) => saveBarVariant(on ? 'labels' : 'icons') });

  return (
    <SettingsCard id="appearance" icon="palette" title={t('device-appearance')}
      description={t('device-appearance-intro', { name: themeName(themeStore.active()) })}
      end={<ResetSection settings={phone ? [colorScheme, languageSetting, sync.setting] : [colorScheme, languageSetting, placeNames, sync.setting]} />}>
      <PreferenceRow setting={colorScheme}>
        {(labelId) => <SegmentedControl labelledBy={labelId} value={colorScheme.value} onChange={colorScheme.write}
          items={THEME_MODES.map((c) => ({ value: c.id, label: t(c.label), title: t(c.title), icon: <Icon name={c.icon} className="size-3.5" /> }))} />}
      </PreferenceRow>
      <PreferenceRow setting={languageSetting}>
        {() => <LanguageControl compact preference={languageSetting.value} unsaved={unsaved} onChoose={languageSetting.write} />}
      </PreferenceRow>
      {!phone && <PreferenceRow setting={placeNames}>
        {(labelId, hintId) => <Toggle labelledBy={labelId} describedBy={hintId} checked={placeNames.value} onChange={placeNames.write} />}
      </PreferenceRow>}
      {openCards && <SettingRow label={t('cards-heading')} hint={t('cards-default', { name })}>
        {(_, hintId) => <Button size="sm" onClick={openCards} aria-describedby={hintId} data-settings-cards="">
          <Icon name="idCard" />{t('cards-choose-design')}
        </Button>}
      </SettingRow>}
      {onTheme && <SettingRow label={t('settings-theme-more')} hint={t('settings-theme-more-hint')}>
        {() => <>
          <Button variant="ghost" size="sm" onClick={onTheme}>{t('theme-edit')}</Button>
          <a className="kit-btn kit-btn--ghost kit-btn--sm" href="#/catalog" data-gallery-link="">{t('catalog-gallery-open')}</a>
        </>}
      </SettingRow>}
      <MoreRows changed={sync.setting.changed}>
        <ThemeSyncRow {...sync} />
      </MoreRows>
    </SettingsCard>
  );
}
