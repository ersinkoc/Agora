// t-5516 step 8 (docs/reviews/2026-12-09-settings-audit.md, "Export and import of settings"): this browser's choices in Settings as one
// file, and that file applied in another browser. It holds every row of the register (settings/register.ts) that this browser keeps, by its
// id; a row kept in your Agora (`usesHub`) is not in it, so nothing of the hub, no key and no secret is ever written. Each row reads and
// writes the store that owns it, so Settings, the palette and a pane's menu agree afterwards. Reading a file is strict: an unknown id or
// a value this version does not know is left out and counted, never guessed.
import { chooseLanguage, getLanguagePreference, type LanguagePreference } from '../i18n';
import { attentionPrefs, NOTIFY_MODES, REMIND_CHOICES, type NotifyMode, type RemindEvery } from '../net/attention';
import { appNotify, desktopNotifyPrefs } from '../net/desktopNotify';
import { IDLE_CHOICES, idleMinutes, setIdleMinutes, type IdleMinutes } from '../net/idle';
import { loadBarVariant, saveBarVariant } from '../shell/nav';
import { soundPrefs } from '../net/sounds';
import { setShowCommandNames } from '../keys/commandNames';
import { LINE_HEIGHTS, SCROLLBACKS, TERMINAL_COLOURS, setTerminalPrefs, terminalPrefs } from '../terminal/prefs';
import { themeStore, type Mode } from '../themes/store';
import type { Corners, Room } from '../themes/shape';
import { AGENT_LOOK_VALUES, getAgentLook, setAgentLook, type AgentLook } from '../themes/agentLook';

export const SETTINGS_FILE_KIND = 'agora-settings';
export const SETTINGS_FILE_VERSION = 1;
/** The largest file read: a settings file is well under a kilobyte. */
export const SETTINGS_FILE_MAX = 64 * 1024;

const COMMAND_NAMES_KEY = 'ui.keys.showCommandNames';
const commandNamesShown = (): boolean => { try { return localStorage.getItem(COMMAND_NAMES_KEY) === 'true'; } catch { return false; } };

/** How one row is read and applied. `apply` gets a value already checked by `valid`; it returns false when this browser cannot take it
 *  now (notifications the browser has not allowed yet). */
interface Transfer<V> {
  read: () => V;
  valid: (raw: unknown) => raw is V;
  apply: (value: V) => boolean;
}
const oneOf = <V,>(values: readonly V[]) => (raw: unknown): raw is V => (values as readonly unknown[]).includes(raw);
const bool = (raw: unknown): raw is boolean => typeof raw === 'boolean';
const row = <V,>(t: Transfer<V>): Transfer<unknown> => t as Transfer<unknown>;
const notificationsAllowed = () => typeof Notification !== 'undefined' && Notification.permission === 'granted';

interface Triggers { needsYou: boolean; finished: boolean }

/** Every register row this browser keeps, by its id (a test holds this list to the register). */
export const TRANSFERS: Readonly<Record<string, Transfer<unknown>>> = {
  'color-scheme': row<Mode>({ read: () => themeStore.state().mode, valid: oneOf<Mode>(['system', 'dark', 'light']), apply: (v) => { themeStore.setMode(v); return true; } }),
  corners: row<Corners>({ read: () => themeStore.shape().corners, valid: oneOf<Corners>(['theme', 'sharp', 'balanced', 'round']), apply: (v) => { themeStore.setShape({ corners: v }); return true; } }),
  room: row<Room>({ read: () => themeStore.shape().room, valid: oneOf<Room>(['theme', 'compact', 'roomy']), apply: (v) => { themeStore.setShape({ room: v }); return true; } }),
  'agent-look': row<AgentLook>({ read: getAgentLook, valid: oneOf<AgentLook>(AGENT_LOOK_VALUES), apply: (v) => { setAgentLook(v); return true; } }),
  language: row<LanguagePreference>({ read: getLanguagePreference, valid: oneOf<LanguagePreference>(['system', 'en', 'tr']), apply: (v) => { chooseLanguage(v); return true; } }),
  'place-names': row<boolean>({ read: () => loadBarVariant() === 'labels', valid: bool, apply: (v) => { saveBarVariant(v ? 'labels' : 'icons'); return true; } }),
  // The browser's notifications need its permission, which only a press in Settings asks for: a file turns them on only where it was given.
  // t-13635: inside the desktop app the row is the app's own notifications (Settings › Notifications), on or off; a browser's choice means
  // the same wish there, and the app's "on" is a browser's notifications without names.
  'background-notifications': row<NotifyMode | 'on'>({
    read: () => (appNotify.supported() ? (desktopNotifyPrefs.get().on ? 'on' : 'off') : attentionPrefs.notify()),
    valid: oneOf<NotifyMode | 'on'>([...NOTIFY_MODES, 'on']),
    apply: (v) => {
      if (appNotify.supported()) { desktopNotifyPrefs.set({ on: v !== 'off' }); return true; }
      const mode: NotifyMode = v === 'on' ? 'generic' : v;
      if (mode !== 'off' && !notificationsAllowed()) return false;
      attentionPrefs.setNotify(mode);
      return true;
    },
  }),
  sounds: row<boolean>({ read: () => soundPrefs.get().on, valid: bool, apply: (v) => { soundPrefs.set({ on: v }); return true; } }),
  'tell-when': row<Triggers>({
    // As the row shows it: in the app, on when the sounds or the app's notifications tell.
    read: () => {
      const sound = soundPrefs.get();
      const app = appNotify.supported() ? desktopNotifyPrefs.get() : undefined;
      return { needsYou: sound.needsYou || !!app?.needsYou, finished: sound.finished || !!app?.finished };
    },
    valid: (raw): raw is Triggers => !!raw && typeof raw === 'object' && bool((raw as Triggers).needsYou) && bool((raw as Triggers).finished),
    apply: (v) => { const c = { needsYou: v.needsYou, finished: v.finished }; soundPrefs.set(c); desktopNotifyPrefs.set(c); return true; },
  }),
  'remind-waiting': row<RemindEvery>({ read: () => attentionPrefs.remind(), valid: oneOf(REMIND_CHOICES), apply: (v) => { attentionPrefs.setRemind(v); return true; } }),
  'terminal-colours': row({ read: () => terminalPrefs().colours, valid: oneOf(TERMINAL_COLOURS), apply: (v) => { setTerminalPrefs({ colours: v }); return true; } }),
  'line-spacing': row({ read: () => terminalPrefs().lineHeight, valid: oneOf(LINE_HEIGHTS), apply: (v) => { setTerminalPrefs({ lineHeight: v }); return true; } }),
  'terminal-history': row({ read: () => terminalPrefs().scrollback, valid: oneOf(SCROLLBACKS), apply: (v) => { setTerminalPrefs({ scrollback: v }); return true; } }),
  'copy-on-select': row<boolean>({ read: () => terminalPrefs().copyOnSelect, valid: bool, apply: (v) => { setTerminalPrefs({ copyOnSelect: v }); return true; } }),
  'readable-colors': row<boolean>({ read: () => terminalPrefs().readable, valid: bool, apply: (v) => { setTerminalPrefs({ readable: v }); return true; } }),
  'idle-lock': row<IdleMinutes>({ read: () => idleMinutes(), valid: oneOf(IDLE_CHOICES), apply: (v) => { setIdleMinutes(v); return true; } }),
  'terminal-gpu': row<boolean>({ read: () => terminalPrefs().gpu, valid: bool, apply: (v) => { setTerminalPrefs({ gpu: v }); return true; } }),
  'show-command-names': row<boolean>({ read: commandNamesShown, valid: bool, apply: (v) => { setShowCommandNames(v); return true; } }),
};

/** The file's text: this browser's value of every row, in the register's order. */
export function exportSettings(): string {
  const settings: Record<string, unknown> = {};
  for (const [id, t] of Object.entries(TRANSFERS)) settings[id] = t.read();
  return `${JSON.stringify({ kind: SETTINGS_FILE_KIND, version: SETTINGS_FILE_VERSION, settings }, null, 2)}\n`;
}

/** What reading a file came to: `bad` when it is not a settings file this version reads (nothing was applied then). */
export type ImportResult =
  | { readonly bad: true }
  | { readonly bad: false; readonly applied: number; readonly skipped: number; readonly notNow: readonly string[] };

/** Applies a settings file: every row it holds that this version knows with a value it knows. `notNow`: rows this browser cannot take now. */
export function importSettings(text: string): ImportResult {
  if (text.length > SETTINGS_FILE_MAX) return { bad: true };
  let file: unknown;
  try { file = JSON.parse(text); } catch { return { bad: true }; }
  if (!file || typeof file !== 'object') return { bad: true };
  const f = file as { kind?: unknown; version?: unknown; settings?: unknown };
  if (f.kind !== SETTINGS_FILE_KIND || f.version !== SETTINGS_FILE_VERSION || !f.settings || typeof f.settings !== 'object' || Array.isArray(f.settings)) return { bad: true };
  let applied = 0;
  let skipped = 0;
  const notNow: string[] = [];
  for (const [id, value] of Object.entries(f.settings as Record<string, unknown>)) {
    const t = Object.prototype.hasOwnProperty.call(TRANSFERS, id) ? TRANSFERS[id] : undefined;
    if (!t || !t.valid(value)) { skipped += 1; continue; }
    if (t.apply(value)) applied += 1; else notNow.push(id);
  }
  return { bad: false, applied, skipped, notNow };
}
