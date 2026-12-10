// Settings' sections (t-3703, docs/reviews/2026-12-07-settings-regroup.md §2): eleven short sections in four groups, which of them a
// window shows, and where each old `#/device/<anchor>` lands now. Pure data, so the second area and the tests read the same list.
import type { IconName } from '../../../components/Icon';

export type SettingsSection =
  | 'appearance' | 'notifications' | 'terminal' | 'keyboard'
  | 'agents' | 'helpers' | 'shared' | 'plugins'
  | 'sign-in' | 'devices'
  | 'about' | 'advanced';

export interface SectionDef {
  readonly id: SettingsSection;
  /** The Fluent key of its name, in the second area and the breadcrumb. */
  readonly labelKey: string;
  readonly icon: IconName;
}

export interface SectionGroup {
  /** The group's short title; undefined draws only a gap (Advanced stands alone). */
  readonly labelKey?: string;
  readonly sections: readonly SectionDef[];
}

export const SETTINGS_GROUPS: readonly SectionGroup[] = [
  { labelKey: 'shell-settings-group-window', sections: [
    { id: 'appearance', labelKey: 'shell-settings-appearance', icon: 'palette' },
    { id: 'notifications', labelKey: 'shell-settings-notifications', icon: 'bell' },
    { id: 'terminal', labelKey: 'shell-settings-terminal', icon: 'terminal' },
    { id: 'keyboard', labelKey: 'shell-settings-keyboard', icon: 'keyboard' },
  ] },
  { labelKey: 'shell-settings-group-agents', sections: [
    { id: 'agents', labelKey: 'shell-settings-agents', icon: 'agents' },
    { id: 'helpers', labelKey: 'shell-settings-helpers', icon: 'plus' },
    { id: 'shared', labelKey: 'shell-settings-shared', icon: 'puzzle' },
    { id: 'plugins', labelKey: 'shell-settings-plugins', icon: 'puzzle' },
  ] },
  { labelKey: 'shell-settings-group-security', sections: [
    { id: 'sign-in', labelKey: 'shell-settings-sign-in', icon: 'lock' },
    { id: 'devices', labelKey: 'shell-settings-devices', icon: 'globe' },
  ] },
  // Audit 2026-12-09: after a gap, About and updates, then Advanced.
  { sections: [
    { id: 'about', labelKey: 'shell-settings-about', icon: 'download' },
    { id: 'advanced', labelKey: 'shell-settings-advanced', icon: 'settings' },
  ] },
];

export const SETTINGS_SECTIONS: readonly SectionDef[] = SETTINGS_GROUPS.flatMap((g) => g.sections);

/** What this window can offer; a section that does not apply stays out, as today's `show` flags do. */
export interface SettingsReach {
  /** Signed in to a hub (Sign-in and lock, Devices and trust, Shared with agents need one). */
  readonly hub: boolean;
  /** The machines' agent kinds can be read (Agents). */
  readonly agents: boolean;
  /** A shared-with-agents source is open (Shared with agents). */
  readonly shared: boolean;
}

export function shownSection(id: SettingsSection, reach: SettingsReach): boolean {
  switch (id) {
    case 'agents': return reach.agents;
    case 'shared': return reach.shared;
    case 'sign-in': case 'devices': return reach.hub;
    default: return true;
  }
}

/** The groups this window shows, empty groups left out. */
export const shownGroups = (reach: SettingsReach): SectionGroup[] =>
  SETTINGS_GROUPS.map((g) => ({ ...g, sections: g.sections.filter((s) => shownSection(s.id, reach)) })).filter((g) => g.sections.length > 0);

/** Where an anchor lands: a section, or the Machines place (the Machines card left Settings). Old anchors keep working, so a saved link
 *  or a bookmark still lands (regroup §2, "Old anchors and words that name a place"). Unknown anchors land nowhere. */
export type SettingsTarget = { readonly section: SettingsSection } | { readonly place: 'machines' };

const OLD_ANCHORS: Readonly<Record<string, SettingsSection>> = {
  device: 'devices',
  sounds: 'notifications',
  'app-notifications': 'notifications',
  passkeys: 'sign-in',
  lock: 'sign-in',
  sessions: 'sign-in',
  helper: 'helpers',
};

export function settingsTarget(anchor: string | undefined): SettingsTarget | undefined {
  if (!anchor) return undefined;
  if (anchor === 'machines') return { place: 'machines' };
  const old = Object.prototype.hasOwnProperty.call(OLD_ANCHORS, anchor) ? OLD_ANCHORS[anchor] : undefined;
  if (old) return { section: old };
  const now = SETTINGS_SECTIONS.find((s) => s.id === anchor);
  return now ? { section: now.id } : undefined;
}

/** The section a window opens on when none is chosen yet: the first it shows. */
export const firstSection = (reach: SettingsReach): SettingsSection => shownGroups(reach)[0]?.sections[0]?.id ?? 'appearance';
