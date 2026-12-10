import type { PaletteItem } from '../components/CommandPalette';
import { rank } from '../fuzzy';
import { getLanguage, t } from '../i18n';
import { settingsTarget, shownSection, type SettingsReach, type SettingsSection } from '../shell/places/settings/sections';
import { SETTINGS_REGISTER } from './register';

interface SearchScope {
  reach: SettingsReach;
  legacy?: { devices?: 'device' | 'devices' };
}

export interface SettingsSearchEntry {
  readonly section: SettingsSection;
  readonly sectionLabel: string;
  readonly anchor: string;
  readonly row?: string;
  readonly label: string;
  readonly words: string;
  readonly icon: NonNullable<PaletteItem['icon']>;
}

// The legacy page uses its existing anchors. Sections and individual rows absent there become searchable when that page uses the shell.
const LEGACY_ANCHORS: Partial<Record<SettingsSection, string>> = {
  appearance: 'appearance',
  notifications: 'notifications',
  keyboard: 'keyboard',
  agents: 'agents',
  helpers: 'helper',
  shared: 'shared',
  'sign-in': 'lock',
};
const SECTION_DESCRIPTIONS: Partial<Record<SettingsSection, string>> = {
  notifications: 'shell-settings-notifications-line',
  terminal: 'shell-settings-terminal-line',
  plugins: 'plugins-intro',
  'sign-in': 'device-passkey-intro',
  devices: 'device-others-desc',
  about: 'shell-settings-about-line',
  advanced: 'shell-settings-advanced-line',
};
const LEGACY_ROWS = new Set(['color-scheme', 'language', 'theme-sync', 'idle-lock']);

export function settingsSearchEntries({ reach, legacy }: SearchScope): SettingsSearchEntry[] {
  return SETTINGS_REGISTER.sections.flatMap((section) => {
    if (!shownSection(section.id, reach)) return [];
    const anchor = legacy ? (section.id === 'devices' ? legacy.devices : LEGACY_ANCHORS[section.id]) : section.id;
    if (!anchor) return [];
    const sectionLabel = t(section.labelKey);
    const description = SECTION_DESCRIPTIONS[section.id];
    const words = description ? `${sectionLabel} ${t(description)}` : sectionLabel;
    const entry: SettingsSearchEntry = { section: section.id, sectionLabel, anchor, label: sectionLabel, words, icon: section.icon };
    const rows = SETTINGS_REGISTER.rows.filter((row) => row.section === section.id && (!legacy || LEGACY_ROWS.has(row.id)));
    return [entry, ...rows.map((row) => {
      const label = t(row.labelKey);
      return {
        ...entry,
        row: row.id,
        label,
        words: [label, sectionLabel, row.descKey ? t(row.descKey) : '', ...(row.keywords ?? []).map((key) => t(key))].join(' '),
      };
    })];
  });
}

export const settingsSearchText = (text: string): string => text.toLocaleLowerCase(getLanguage());
export const findSettings = (entries: readonly SettingsSearchEntry[], query: string): SettingsSearchEntry[] =>
  query.trim() ? rank(entries, settingsSearchText(query), (entry) => settingsSearchText(entry.words), () => true) : [];

export const settingsEntryPath = (entry: SettingsSearchEntry): string => entry.row ? `${entry.anchor}/${entry.row}` : entry.anchor;

export function settingsPaletteEntries(scope: SearchScope, go: (path: string) => void): PaletteItem[] {
  return settingsSearchEntries(scope).map((entry) => ({
    id: `settings-${entry.row ?? entry.section}`,
    label: t('settings-palette-item', { name: entry.label }),
    searchText: entry.words,
    queryOnly: true,
    group: 'go',
    icon: entry.icon,
    run: () => go(settingsEntryPath(entry)),
  }));
}

export function settingsSelection(path: string | undefined): { section: SettingsSection; row?: string } | { place: 'machines' } | undefined {
  const parts = path?.split('/') ?? [];
  const [anchor, row] = parts;
  const target = settingsTarget(anchor);
  if (!target || 'place' in target) return target;
  const setting = parts.length === 2 && SETTINGS_REGISTER.rows.find((entry) => entry.id === row && entry.section === target.section);
  return setting ? { ...target, row: setting.id } : target;
}
