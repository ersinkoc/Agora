import { searchFold } from '../searchFold';
import type { PaletteItem } from '../components/CommandPalette';
import { rank } from '../fuzzy';
import { getLanguage, t } from '../i18n';
import { settingsTarget, shownSection, type SettingsReach, type SettingsSection } from '../shell/places/settings/sections';
import { SETTINGS_REGISTER } from './register';

interface SearchScope {
  reach: SettingsReach;
  /** The phone's frame: rows only a wide window has (`wide`) are not found there. */
  phone?: boolean;
}

export interface SettingsSearchEntry {
  readonly section: SettingsSection | 'accounts' | 'updates' | 'flows';
  readonly sectionLabel: string;
  readonly anchor: string;
  readonly place?: 'board' | 'usage' | 'machines';
  readonly row?: string;
  readonly label: string;
  readonly words: string;
  readonly icon: NonNullable<PaletteItem['icon']>;
}

const SECTION_DESCRIPTIONS: Partial<Record<SettingsSection, string>> = {
  notifications: 'shell-settings-notifications-line',
  terminal: 'shell-settings-terminal-line',
  plugins: 'plugins-intro',
  'sign-in': 'device-passkey-intro',
  devices: 'device-others-desc',
  about: 'shell-settings-about-line',
  advanced: 'shell-settings-advanced-line',
};
export function settingsSearchEntries({ reach, phone = false }: SearchScope): SettingsSearchEntry[] {
  const entries: SettingsSearchEntry[] = SETTINGS_REGISTER.sections.flatMap((section) => {
    if (!shownSection(section.id, reach)) return [];
    const anchor = section.id;
    const sectionLabel = t(section.labelKey);
    const description = SECTION_DESCRIPTIONS[section.id];
    const words = description ? `${sectionLabel} ${t(description)}` : sectionLabel;
    const entry: SettingsSearchEntry = { section: section.id, sectionLabel, anchor, label: sectionLabel, words, icon: section.icon };
    const rows = SETTINGS_REGISTER.rows.filter((row) => row.section === section.id && !(phone && 'wide' in row && row.wide));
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
  if (reach.hub) {
    const links = [
      ['accounts', 'usage', 'ide-tab-usage', 'shell-settings-accounts', 'agents'],
      ['updates', 'machines', 'shell-place-machines', 'shell-settings-updates', 'download'],
      ['flows', 'board', 'shell-place-board', 'shell-settings-flows-link', 'flow'],
    ] as const;
    for (const [anchor, place, placeKey, labelKey, icon] of links) {
      const label = t(labelKey);
      const sectionLabel = t(placeKey);
      const hint = place === 'board' ? t('shell-settings-flows-hint') : '';
      entries.push({ anchor, place, label, icon, section: anchor, sectionLabel, words: [label, sectionLabel, hint].join(' ') });
    }
  }
  return entries;
}

export const settingsSearchText = (text: string): string => searchFold(text);
export const findSettings = (entries: readonly SettingsSearchEntry[], query: string): SettingsSearchEntry[] =>
  query.trim() ? rank(entries, settingsSearchText(query), (entry) => settingsSearchText(entry.words), () => true) : [];

export const settingsEntryPath = (entry: SettingsSearchEntry): string => entry.row ? `${entry.anchor}/${entry.row}` : entry.anchor;

export function settingsPaletteEntries(scope: SearchScope, go: (path: string) => void): PaletteItem[] {
  return settingsSearchEntries(scope).map((entry) => ({
    id: `settings-${entry.row ?? entry.anchor}`,
    label: t('settings-palette-item', { name: entry.label }),
    searchText: entry.words,
    queryOnly: true,
    group: 'go',
    icon: entry.icon,
    run: () => go(settingsEntryPath(entry)),
  }));
}

export function settingsSelection(path: string | undefined): { section: SettingsSection; row?: string } | { place: 'machines' | 'board' | 'usage' } | undefined {
  const parts = path?.split('/') ?? [];
  const [anchor, row] = parts;
  const target = settingsTarget(anchor);
  if (!target || 'place' in target) return target;
  if (parts.length === 2 && ((row === 'catalog' && (target.section === 'appearance' || target.section === 'plugins'))
    || (row === 'editor' && target.section === 'appearance'))) return { ...target, row };
  const setting = parts.length === 2 && SETTINGS_REGISTER.rows.find((entry) => entry.id === row && entry.section === target.section);
  return setting ? { ...target, row: setting.id } : target;
}
