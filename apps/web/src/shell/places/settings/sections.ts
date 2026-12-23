// The same section order, scope and bookmark targets serve the shell and the phone.
import type { IconName } from '../../../components/Icon';

export type SettingsSection =
  | 'appearance' | 'notifications' | 'terminal' | 'keyboard'
  | 'agents' | 'helpers' | 'shared' | 'plugins'
  | 'sign-in' | 'devices'
  | 'audit' | 'about' | 'advanced';

export interface SectionDef {
  readonly id: SettingsSection;
  /** The Fluent key of its name, in the second area and the breadcrumb. */
  readonly labelKey: string;
  readonly icon: IconName;
}

export interface SectionGroup {
  readonly labelKey: string;
  readonly sections: readonly SectionDef[];
}

export const SETTINGS_GROUPS: readonly SectionGroup[] = [
  { labelKey: 'shell-settings-group-window', sections: [
    { id: 'appearance', labelKey: 'shell-settings-appearance', icon: 'palette' },
    { id: 'notifications', labelKey: 'shell-settings-notifications', icon: 'bell' },
    { id: 'terminal', labelKey: 'shell-settings-terminal', icon: 'terminal' },
    { id: 'keyboard', labelKey: 'shell-settings-keyboard', icon: 'keyboard' },
  ] },
  { labelKey: 'shell-settings-group-you', sections: [
    { id: 'sign-in', labelKey: 'shell-settings-sign-in', icon: 'lock' },
    { id: 'devices', labelKey: 'shell-settings-devices', icon: 'globe' },
  ] },
  { labelKey: 'shell-settings-group-agora', sections: [
    { id: 'agents', labelKey: 'shell-settings-agents', icon: 'agents' },
    { id: 'helpers', labelKey: 'shell-settings-helpers', icon: 'plus' },
    { id: 'shared', labelKey: 'shell-settings-shared', icon: 'puzzle' },
    { id: 'plugins', labelKey: 'shell-settings-plugins', icon: 'puzzle' },
    { id: 'audit', labelKey: 'audit-title', icon: 'history' },
    { id: 'about', labelKey: 'shell-settings-about', icon: 'download' },
    { id: 'advanced', labelKey: 'shell-settings-advanced', icon: 'settings' },
  ] },
];

export function sectionGroup(id: SettingsSection): SectionGroup {
  const group = SETTINGS_GROUPS.find((g) => g.sections.some((s) => s.id === id));
  if (!group) throw new Error(id);
  return group;
}

export const SETTINGS_SECTIONS: readonly SectionDef[] = SETTINGS_GROUPS.flatMap((g) => g.sections);

/** What a section's "Applies to" line says (t-13635): its own scope, true for every control in it, and where one of them keeps its choice
 *  elsewhere, that too. "This window" is this browser or this app (t-3977). */
export interface SectionScope { readonly scopeKey: string; readonly widerKey?: string }
const SCOPES: Readonly<Record<SettingsSection, SectionScope>> = {
  appearance: { scopeKey: 'shell-settings-scope-window', widerKey: 'shell-settings-scope-wider-themes' },
  notifications: { scopeKey: 'shell-settings-scope-window' },
  terminal: { scopeKey: 'shell-settings-scope-window' },
  keyboard: { scopeKey: 'shell-settings-scope-window' },
  'sign-in': { scopeKey: 'shell-settings-scope-you', widerKey: 'shell-settings-scope-wider-idle' },
  devices: { scopeKey: 'shell-settings-scope-you' },
  helpers: { scopeKey: 'shell-settings-scope-you' },
  agents: { scopeKey: 'shell-settings-scope-agora' },
  shared: { scopeKey: 'shell-settings-scope-agora' },
  plugins: { scopeKey: 'shell-settings-scope-agora', widerKey: 'shell-settings-scope-wider-plugins' },
  audit: { scopeKey: 'shell-settings-scope-agora' },
  about: { scopeKey: 'shell-settings-scope-agora' },
  advanced: { scopeKey: 'shell-settings-scope-window' },
};
export const sectionScope = (id: SettingsSection): SectionScope => SCOPES[id];

/** What this window can offer; a section that does not apply stays out, as today's `show` flags do. */
export interface SettingsReach {
  /** Signed in to a hub (Sign-in and lock, Devices and trust, Shared with agents need one). */
  readonly hub: boolean;
  /** Only the owner can read activity. */
  readonly audit?: boolean;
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
    case 'audit': return reach.audit === true;
    default: return true;
  }
}

/** The groups this window shows, empty groups left out. */
export const shownGroups = (reach: SettingsReach): SectionGroup[] =>
  SETTINGS_GROUPS.map((g) => ({ ...g, sections: g.sections.filter((s) => shownSection(s.id, reach)) })).filter((g) => g.sections.length > 0);

/** Where an anchor lands: a section, or the Machines place (the Machines card left Settings). Old anchors keep working, so a saved link
 *  or a bookmark still lands (regroup §2, "Old anchors and words that name a place"). Unknown anchors land nowhere. */
export type SettingsTarget = { readonly section: SettingsSection } | { readonly place: 'machines' | 'board' | 'usage' };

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
  if (anchor === 'accounts') return { place: 'usage' };
  if (anchor === 'machines' || anchor === 'updates') return { place: 'machines' };
  if (anchor === 'flows') return { place: 'board' };
  const old = Object.prototype.hasOwnProperty.call(OLD_ANCHORS, anchor) ? OLD_ANCHORS[anchor] : undefined;
  if (old) return { section: old };
  const now = SETTINGS_SECTIONS.find((s) => s.id === anchor);
  return now ? { section: now.id } : undefined;
}

/** The section a window opens on when none is chosen yet: the first it shows. */
export const firstSection = (reach: SettingsReach): SettingsSection => shownGroups(reach)[0]?.sections[0]?.id ?? 'appearance';
