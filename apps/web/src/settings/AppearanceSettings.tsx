import { type ReactNode, useContext, useState, useSyncExternalStore } from 'react';
import { Icon, type IconName } from '../components/Icon';
import { OpenCardDesigns } from '../components/CardDesigns';
import { useCards } from '../components/cardLayouts';
import { viewName } from '../components/ViewMenu';
import { useListView } from '../net/listView';
import { LanguageControl } from '../components/LanguagePicker';
import { Button, SegmentedControl, SettingRow, Toggle } from '../components/kit';
import { PictureChoice } from '../components/kit/Choices';
import { type Corners, CORNER_RADII, type Room } from '../themes/shape';
import { type AgentLook, useAgentLook } from '../themes/agentLook';
import { drawnTokens, looksOf } from '../themes/tokens';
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
  const name = viewName(useListView(cards), cards);
  const theme = useSyncExternalStore(themeStore.subscribe, themeStore.state, themeStore.state);
  const language = useSyncExternalStore(subscribeLanguage, getLanguagePreference, getLanguagePreference);
  const [unsaved, setUnsaved] = useState(false);
  const colorScheme = bindSetting(SETTINGS.colorScheme, theme.mode);
  const languageSetting = bindSetting(SETTINGS.language, { value: language, write: (value) => setUnsaved(!chooseLanguage(value)) });
  const sync = useThemeSyncSetting(themeSync);
  const phone = useSyncExternalStore(subscribePhone, isPhone, () => false); // the phone's frame has no places bar
  const placeNames = bindSetting(SETTINGS.placeNames, { value: useBarVariant() === 'labels', write: (on: boolean) => saveBarVariant(on ? 'labels' : 'icons') });
  const shape = useSyncExternalStore(themeStore.subscribe, themeStore.shape, themeStore.shape);
  const corners = bindSetting(SETTINGS.corners, shape.corners);
  const room = bindSetting(SETTINGS.room, shape.room);
  const agentLook = bindSetting(SETTINGS.agentLook, useAgentLook());
  const activeTheme = themeStore.active();
  const activeScheme = themeStore.scheme();
  const themeRadius = drawnTokens(looksOf(activeTheme)[activeScheme]?.tokens ?? activeTheme.tokens)['radius-s'];
  const cornerItems: { value: Corners; label: string; picture: ReactNode }[] = [
    { value: 'theme', label: t('settings-shape-theme'), picture: <span className="inline-flex h-7 w-12 items-center justify-center border border-line bg-surface-2 text-xs text-muted" style={{ borderRadius: themeRadius }}>Aa</span> },
    { value: 'sharp', label: t('settings-corners-sharp'), picture: <span className="inline-flex h-7 w-12 items-center justify-center border border-line bg-surface-2 text-xs text-muted" style={{ borderRadius: CORNER_RADII.sharp['radius-s'] }}>Aa</span> },
    { value: 'balanced', label: t('settings-corners-balanced'), picture: <span className="inline-flex h-7 w-12 items-center justify-center border border-line bg-surface-2 text-xs text-muted" style={{ borderRadius: CORNER_RADII.balanced['radius-s'] }}>Aa</span> },
    { value: 'round', label: t('settings-corners-round'), picture: <span className="inline-flex h-7 w-12 items-center justify-center border border-line bg-surface-2 text-xs text-muted" style={{ borderRadius: CORNER_RADII.round['radius-s'] }}>Aa</span> },
  ];
  const roomItems: { value: Room; label: string; picture: ReactNode }[] = [
    { value: 'theme', label: t('settings-shape-theme'), picture: <span className="inline-flex h-7 w-12 flex-col justify-center gap-1 px-1.5"><span className="h-1 rounded-xs bg-muted/60" /><span className="h-1 w-3/4 rounded-xs bg-muted/40" /></span> },
    { value: 'compact', label: t('settings-room-compact'), picture: <span className="inline-flex h-7 w-12 flex-col justify-center gap-0.5 px-1.5"><span className="h-1 rounded-xs bg-muted/60" /><span className="h-1 w-3/4 rounded-xs bg-muted/40" /></span> },
    { value: 'roomy', label: t('settings-room-roomy'), picture: <span className="inline-flex h-7 w-12 flex-col justify-center gap-1.5 px-1.5"><span className="h-1 rounded-xs bg-muted/60" /><span className="h-1 w-3/4 rounded-xs bg-muted/40" /></span> },
  ];
  const agentLookItems: { value: AgentLook; label: string; picture: ReactNode }[] = [
    { value: 'logo', label: t('settings-agent-look-logo'), picture: <span className="inline-flex h-7 w-12 items-center justify-center"><span className="inline-flex size-6 items-center justify-center rounded-s border border-line bg-surface-2 text-xs font-semibold text-ink">A</span></span> },
    { value: 'character', label: t('settings-agent-look-character'), picture: <span className="inline-flex h-7 w-12 items-center justify-center"><span className="inline-flex size-6 items-center justify-center rounded-s border border-line bg-surface-2 text-accent"><svg viewBox="0 0 24 24" className="size-4" fill="currentColor" aria-hidden="true"><rect x="4" y="6" width="16" height="12" rx="4" /><rect x="8" y="10" width="2.5" height="2.5" rx="0.8" fill="var(--surface-2)" /><rect x="13.5" y="10" width="2.5" height="2.5" rx="0.8" fill="var(--surface-2)" /></svg></span></span> },
    { value: 'emoji', label: t('settings-agent-look-emoji'), picture: <span className="inline-flex h-7 w-12 items-center justify-center text-sm">🤖</span> },
  ];

  return (
    <SettingsCard id="appearance" icon="palette" title={t('device-appearance')}
      description={t('device-appearance-intro', { name: themeName(themeStore.active()) })}
      end={<ResetSection settings={phone ? [colorScheme, corners, room, agentLook, languageSetting, sync.setting] : [colorScheme, corners, room, agentLook, languageSetting, placeNames, sync.setting]} />}>
      <PreferenceRow setting={colorScheme}>
        {(labelId) => <SegmentedControl labelledBy={labelId} value={colorScheme.value} onChange={colorScheme.write}
          items={THEME_MODES.map((c) => ({ value: c.id, label: t(c.label), title: t(c.title), icon: <Icon name={c.icon} className="size-3.5" /> }))} />}
      </PreferenceRow>
      <PreferenceRow setting={corners}>
        {() => <div data-settings-corners=""><PictureChoice label={t('settings-corners')} items={cornerItems} value={corners.value} onChange={corners.write} /></div>}
      </PreferenceRow>
      <PreferenceRow setting={room}>
        {() => <div data-settings-room=""><PictureChoice label={t('settings-room')} items={roomItems} value={room.value} onChange={room.write} /></div>}
      </PreferenceRow>
      <PreferenceRow setting={agentLook}>
        {() => <div data-settings-agent-look=""><PictureChoice label={t('settings-agent-look')} items={agentLookItems} value={agentLook.value} onChange={agentLook.write} /></div>}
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
