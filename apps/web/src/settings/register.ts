import { getLanguage, t, type LanguagePreference } from '../i18n';
import { DESKTOP_NOTIFY_DEFAULTS } from '../net/desktopNotify';
import type { IdleMinutes } from '../net/idle';
import { REMIND_DEFAULT, type NotifyMode, type RemindEvery } from '../net/attention';
import { SOUND_DEFAULTS } from '../net/sounds';
import { SETTINGS_SECTIONS, type SettingsSection } from '../shell/places/settings/sections';
import { DEFAULT_PREFS, setTerminalPrefs, type TerminalPrefs } from '../terminal/prefs';
import { type Mode, themeStore } from '../themes/store';
import type { Corners, Room } from '../themes/shape';
import { type AgentLook, setAgentLook } from '../themes/agentLook';
import type { ThemeSync } from '../themes/sync';

interface SettingDefinition<Value, Source> {
  readonly id: string;
  readonly section: SettingsSection;
  readonly labelKey: string;
  readonly descKey?: string;
  readonly keywords?: readonly string[];
  readonly advanced?: boolean;
  readonly usesHub?: boolean;
  /** Only a window wide enough to draw the places bar has it: the phone's frame neither shows it nor finds it. */
  readonly wide?: boolean;
  readonly default: Value;
  readonly defaultName: () => string;
  read: (source: Source) => Value;
  write: (source: Source, value: Value) => void;
  isDefault?: (value: Value) => boolean;
}

export interface SettingReset {
  readonly id: string;
  readonly labelKey: string;
  readonly descKey?: string;
  readonly usesHub?: boolean;
  readonly changed: boolean;
  readonly canReset: boolean;
  readonly defaultName: () => string;
  reset: () => void;
}

type Setting<Value> = SettingReset & { readonly value: Value; write: (value: Value) => void };

export function bindSetting<Value, Source>(definition: SettingDefinition<Value, Source>, source: NoInfer<Source>, available = true): Setting<Value> {
  const value = definition.read(source);
  const isDefault = definition.isDefault ?? ((current) => Object.is(current, definition.default));
  const changed = !isDefault(value);
  const canReset = available && changed;
  return {
    id: definition.id,
    labelKey: definition.labelKey,
    descKey: definition.descKey,
    usesHub: definition.usesHub,
    defaultName: definition.defaultName,
    value,
    changed,
    canReset,
    write: (next) => definition.write(source, next),
    reset: () => { if (canReset) definition.write(source, definition.default); },
  };
}

const setting = <Value, Source>(definition: SettingDefinition<Value, Source>) => definition;
const word = (key: string) => () => t(key);
const onOff = (value: boolean) => word(value ? 'settings-value-on' : 'settings-value-off');

interface Control<Value> { value: Value; write: (value: Value) => void }
function control<Value>(definition: Omit<SettingDefinition<Value, Control<Value>>, 'read' | 'write'>) {
  return setting<Value, Control<Value>>({ ...definition, read: (source) => source.value, write: (source, value) => source.write(value) });
}

function terminal<Key extends keyof TerminalPrefs>(key: Key, definition: Omit<SettingDefinition<TerminalPrefs[Key], TerminalPrefs>, 'read' | 'write' | 'default'>) {
  return setting<TerminalPrefs[Key], TerminalPrefs>({
    ...definition,
    default: DEFAULT_PREFS[key],
    read: (source) => source[key],
    write: (_source, value) => setTerminalPrefs({ [key]: value }),
  });
}

export type BackgroundNotification = NotifyMode | 'on';
export interface NotificationTriggers { needsYou: boolean; finished: boolean }
const defaultTriggers: NotificationTriggers = { needsYou: SOUND_DEFAULTS.needsYou, finished: SOUND_DEFAULTS.finished };

// The register indexes the existing preference owners. Binding a row supplies its live value and any local capability checks.
export const SETTINGS = {
  colorScheme: setting<Mode, Mode>({
    id: 'color-scheme', section: 'appearance', labelKey: 'theme-label',
    keywords: ['settings-search-color-scheme'],
    default: 'system', defaultName: word('theme-system-short'),
    read: (mode) => mode, write: (_mode, next) => themeStore.setMode(next),
  }),
  corners: setting<Corners, Corners>({
    id: 'corners', section: 'appearance', labelKey: 'settings-corners', descKey: 'settings-corners-hint',
    default: 'theme', defaultName: word('settings-shape-theme'),
    read: (corners) => corners, write: (_corners, next) => themeStore.setShape({ corners: next }),
  }),
  room: setting<Room, Room>({
    id: 'room', section: 'appearance', labelKey: 'settings-room', descKey: 'settings-room-hint',
    default: 'theme', defaultName: word('settings-shape-theme'),
    read: (room) => room, write: (_room, next) => themeStore.setShape({ room: next }),
  }),
  agentLook: setting<AgentLook, AgentLook>({
    id: 'agent-look', section: 'appearance', labelKey: 'settings-agent-look', descKey: 'settings-agent-look-hint',
    default: 'logo', defaultName: word('settings-agent-look-logo'),
    read: (look) => look, write: (_look, next) => setAgentLook(next),
  }),
  language: control<LanguagePreference>({
    id: 'language', section: 'appearance', labelKey: 'language-label',
    keywords: ['settings-search-language'],
    default: 'system', defaultName: word('language-system'),
  }),
  // ADR-0024 Amendment D move 1: the places bar is icons only by default; its names under the icons are this choice (nav.ts).
  placeNames: control<boolean>({
    id: 'place-names', section: 'appearance', labelKey: 'settings-place-names', descKey: 'settings-place-names-hint',
    keywords: ['settings-search-place-names'], wide: true,
    default: false, defaultName: onOff(false),
  }),
  themeSync: setting<boolean, ThemeSync>({
    id: 'theme-sync', section: 'appearance', labelKey: 'theme-sync-label', usesHub: true,
    keywords: ['settings-search-theme-sync'],
    default: true, defaultName: onOff(true), read: (sync) => sync.enabled(), write: (sync, value) => sync.setEnabled(value),
  }),
  backgroundNotifications: control<BackgroundNotification>({
    id: 'background-notifications', section: 'notifications', labelKey: 'attention-notify-title',
    keywords: ['settings-search-background-notifications'],
    default: DESKTOP_NOTIFY_DEFAULTS.on ? 'on' : 'off', defaultName: onOff(DESKTOP_NOTIFY_DEFAULTS.on),
  }),
  sounds: control<boolean>({
    id: 'sounds', section: 'notifications', labelKey: 'sounds-label',
    default: SOUND_DEFAULTS.on, defaultName: onOff(SOUND_DEFAULTS.on),
  }),
  tellWhen: control<NotificationTriggers>({
    id: 'tell-when', section: 'notifications', labelKey: 'shell-settings-tell-when', descKey: 'shell-settings-tell-when-hint',
    default: defaultTriggers, defaultName: word('settings-value-both'),
    isDefault: (value) => value.needsYou === defaultTriggers.needsYou && value.finished === defaultTriggers.finished,
  }),
  // t-5810: how long a request waits before the window reminds again (0: never).
  remindWaiting: control<RemindEvery>({
    id: 'remind-waiting', section: 'notifications', labelKey: 'attention-remind-title', descKey: 'attention-remind-hint',
    keywords: ['settings-search-remind-waiting'],
    default: REMIND_DEFAULT, defaultName: () => t('attention-remind-minutes', { minutes: REMIND_DEFAULT }),
  }),
  terminalColours: terminal('colours', {
    id: 'terminal-colours', section: 'terminal', labelKey: 'terminal-colours', descKey: 'shell-settings-terminal-colours-hint',
    keywords: ['settings-search-terminal-colours'], defaultName: word('terminal-colours-window'),
  }),
  lineHeight: terminal('lineHeight', {
    id: 'line-spacing', section: 'terminal', labelKey: 'terminal-line-height', descKey: 'shell-settings-row-height-hint',
    keywords: ['settings-search-line-spacing'],
    defaultName: () => new Intl.NumberFormat(getLanguage(), { minimumFractionDigits: 1 }).format(DEFAULT_PREFS.lineHeight),
  }),
  scrollback: terminal('scrollback', {
    id: 'terminal-history', section: 'terminal', labelKey: 'terminal-history', descKey: 'shell-settings-history-hint', advanced: true,
    keywords: ['settings-search-terminal-history'],
    defaultName: () => new Intl.NumberFormat(getLanguage()).format(DEFAULT_PREFS.scrollback),
  }),
  copyOnSelect: terminal('copyOnSelect', {
    id: 'copy-on-select', section: 'terminal', labelKey: 'terminal-copy-on-select', defaultName: onOff(DEFAULT_PREFS.copyOnSelect),
  }),
  readable: terminal('readable', {
    id: 'readable-colors', section: 'terminal', labelKey: 'terminal-readable', descKey: 'shell-settings-readable-hint', advanced: true,
    defaultName: onOff(DEFAULT_PREFS.readable),
  }),
  idleLock: control<IdleMinutes>({
    id: 'idle-lock', section: 'sign-in', labelKey: 'idle-lock', descKey: 'idle-lock-hint',
    keywords: ['settings-search-idle-lock'],
    default: 0, defaultName: word('idle-lock-off'),
  }),
  gpu: terminal('gpu', {
    id: 'terminal-gpu', section: 'advanced', labelKey: 'shell-settings-gpu', descKey: 'shell-settings-gpu-hint',
    defaultName: onOff(DEFAULT_PREFS.gpu), advanced: true,
  }),
  commandNames: control<boolean>({
    id: 'show-command-names', section: 'advanced', labelKey: 'shell-settings-command-names', descKey: 'shell-settings-command-names-hint',
    keywords: ['settings-search-show-command-names'],
    default: false, defaultName: onOff(false), advanced: true,
  }),
} as const;

// Collections and actions are discoverable by section and have no value or reset adapter.
export const SETTINGS_REGISTER = { rows: Object.values(SETTINGS), sections: SETTINGS_SECTIONS } as const;
