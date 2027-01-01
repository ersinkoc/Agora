// Every action of the window as a named command (ADR-0068 decision 6, docs/ux/keybindings.md): a stable id, its name (a Fluent key),
// where it acts, the heading the command palette lists it under, and its default keys. This list is data: the handlers are given by
// the parts of the window that can run them, while they are on screen (registry.ts). Ids are never renamed or reused, since a person's
// keybindings file names them.
import type { PaletteGroup } from '../components/CommandPalette';
import type { IconName } from '../components/Icon';
import { GLOBAL_PANEL_COMMANDS, TOOL_PANELS } from '../layout/panels';
import { PRESETS } from '../layout/engine';
import { type Binding, type Stroke, parseBinding, strokeText } from './strokes';

/**
 * Where a command acts, which is also when it is offered:
 * - `anywhere`: on every page;
 * - `window`: the window with its panes (not a phone, not Settings);
 * - `pane`: the pane in focus;
 * - `tabs`: a tab of the pane group in focus;
 * - `side`: the side panel's rail;
 * - `list`: the project row in focus in the left list (docs/ux/sidebar-projects.md).
 */
export type CommandContext = 'anywhere' | 'window' | 'pane' | 'tabs' | 'side' | 'list';

export interface CommandDef {
  id: string;
  /** Its name, a Fluent key, with its arguments. */
  label: string;
  args?: Record<string, string | number>;
  group: PaletteGroup;
  icon?: IconName;
  context: CommandContext;
  /** The keys it has when the person changed nothing; several are alternatives (Ctrl+K and ⌘K). */
  keys: readonly string[];
  /** Fixed: its keys are not the person's to change, and no other command may have them (ADR-0114 safe mode). */
  fixed?: boolean;
  /** Not listed in the command palette, with the reason: `palette.open` is the palette, already open. */
  notInPalette?: boolean;
  /** Its handler moves the keyboard somewhere (t-6414). From the palette it runs once the palette has closed, in place of the palette's
   *  handing the keyboard back to where it was, which would undo it. */
  movesFocus?: boolean;
  /** ADR-0114 Amendment B (B6): a plugin's command. Its name is the plugin's own text (plain, checked with its manifest), never a Fluent
   *  key: shown as "⟨plugin name⟩: ⟨command name⟩" beside the Plugin marker. */
  plugin?: { readonly id: string; readonly name: string; readonly command: string; readonly dev: boolean };
}

// The tools' icons, as the palette showed them before this rung.
const TOOL_ICON: Record<(typeof TOOL_PANELS)[number], IconName> = { terminal: 'terminal', changes: 'diff', files: 'files', manager: 'folder' };
const n9 = Array.from({ length: 9 }, (_, i) => i + 1);
const n6 = n9.slice(0, 6);

// t-11609: each pane a panel command opens, with the icon its place has (Preview its own).
const PANEL_ICON: Partial<Record<string, IconName>> = { fleet: 'home', approvals: 'bell', tasks: 'board', messages: 'chat', usage: 'gauge', preview: 'monitor', map: 'map', theme: 'palette' };
export const COMMANDS: readonly CommandDef[] = [
  { id: 'palette.open', label: 'palette-title', group: 'actions', icon: 'search', context: 'anywhere', keys: ['ctrl+k', 'meta+k', 'ctrl+shift+k'], notInPalette: true },
  { id: 'attention.next', label: 'palette-next-attention', group: 'go', icon: 'bell', context: 'anywhere', keys: ['n'] },
  { id: 'go.home', label: 'palette-go-home', group: 'go', icon: 'grid', context: 'anywhere', keys: [] },
  { id: 'agent.start', label: 'action-start-agent', group: 'actions', icon: 'plus', context: 'anywhere', keys: [] },
  // ADR-0096: start the person's default ready agent ("Helper") through the ordinary start window.
  // docs/ux/sidebar-projects.md (t-2307): on a focused project row, what its + does. The palette lists each project instead.
  { id: 'project.start-here', label: 'palette-project-start-here', group: 'actions', icon: 'plus', context: 'list', keys: ['a'], notInPalette: true },
  { id: 'helper.start', label: 'palette-start-helper', group: 'actions', icon: 'plus', context: 'anywhere', keys: [] },
  ...TOOL_PANELS.map((p): CommandDef => ({ id: `tool.${p}`, label: `palette-open-${p}`, group: 'actions', icon: TOOL_ICON[p], context: 'window', keys: [] })),
  // A pane's row says it is a pane ("Projects pane"): the palette also lists the place of the same name (t-11609).
  ...GLOBAL_PANEL_COMMANDS.map(({ id, label }): CommandDef => ({ id: `panel.${id}`, label: 'panel-as-pane', args: { name: label }, group: 'actions', icon: PANEL_ICON[id] ?? 'layout', context: 'anywhere', keys: [] })),
  { id: 'clipboard.open', label: 'clipboard-window-title', group: 'actions', icon: 'copy', context: 'anywhere', keys: [] },
  { id: 'terminal.new', label: 'palette-new-terminal', group: 'actions', icon: 'terminal', context: 'window', keys: [] },
  { id: 'go.machines', label: 'palette-go-machines', group: 'go', icon: 'machine', context: 'anywhere', keys: [] },
  { id: 'machines.allow', label: 'pair-window-allow', group: 'actions', icon: 'plus', context: 'anywhere', keys: [] },
  { id: 'window.lock', label: 'lock-now', group: 'actions', icon: 'lock', context: 'anywhere', keys: [] },
  { id: 'link.reconnect', label: 'palette-reconnect', group: 'actions', icon: 'restore', context: 'anywhere', keys: [] },
  { id: 'go.settings', label: 'palette-settings', group: 'go', icon: 'settings', context: 'anywhere', keys: [] },
  { id: 'chat.everyone', label: 'everyone-command', group: 'go', icon: 'globe', context: 'anywhere', keys: [], movesFocus: true },
  { id: 'help.manual', label: 'help-manual-command', group: 'actions', icon: 'info', context: 'anywhere', keys: [] },
  { id: 'go.keyboard', label: 'palette-keyboard', group: 'go', icon: 'keyboard', context: 'anywhere', keys: [] },
  { id: 'go.audit', label: 'audit-link', group: 'go', icon: 'history', context: 'anywhere', keys: [] },
  ...(['system', 'en', 'tr'] as const).map((l): CommandDef => ({ id: `language.${l}`, label: 'palette-language', args: { name: `language-${l}` }, group: 'appearance', icon: 'globe', context: 'anywhere', keys: [] })),
  { id: 'cards.editor', label: 'cards-heading', group: 'appearance', icon: 'idCard', context: 'anywhere', keys: [], movesFocus: true },
  { id: 'theme.editor', label: 'palette-theme-editor', group: 'appearance', icon: 'pencil', context: 'anywhere', keys: [] },
  { id: 'plugins.open', label: 'palette-plugins', group: 'appearance', icon: 'puzzle', context: 'anywhere', keys: [] },
  // ADR-0120: the Gallery of the community catalogs.
  { id: 'gallery.open', label: 'palette-gallery', group: 'appearance', icon: 'palette', context: 'anywhere', keys: [] },
  // The safe-mode key (ADR-0114): heard by the window before anything else (plugins/safe.ts `installSafeKey`), never through this list,
  // and no keybinding can move it or take it (FIXED_KEYS).
  { id: 'window.safe-mode', label: 'palette-safe-mode', group: 'appearance', icon: 'puzzle', context: 'anywhere', keys: ['ctrl+alt+shift+s', 'alt+shift+meta+s'], fixed: true },
  // t-3985: the desktop app's zoom steps (ADR-0048 Amendment C's `page_zoom`, net/desktopZoom.ts), offered only inside the app (App.tsx):
  // Windows and Linux have no View menu there (t-3979). Their default keys are the app's zoom keys, so the palette and menus show them;
  // in the app `installDesktopZoom` hears Ctrl+=, Ctrl+- and Ctrl+0 first (outside a terminal, which keeps them) and the native menu
  // takes ⌘=, ⌘- and ⌘0, so these bindings add no second step. In a browser the commands cannot act and the browser zooms.
  { id: 'window.zoom-in', label: 'palette-zoom-in', group: 'appearance', icon: 'search', context: 'anywhere', keys: ['ctrl+=', 'meta+='] },
  { id: 'window.zoom-out', label: 'palette-zoom-out', group: 'appearance', icon: 'search', context: 'anywhere', keys: ['ctrl+-', 'meta+-'] },
  { id: 'window.zoom-reset', label: 'palette-zoom-reset', group: 'appearance', icon: 'search', context: 'anywhere', keys: ['ctrl+0', 'meta+0'] },
  // Sounds (main-window.md): on or off for this browser, and the focused pane's agent muted or not.
  { id: 'sounds.toggle', label: 'keys-cmd-sounds', group: 'actions', icon: 'volume', context: 'anywhere', keys: [] },
  { id: 'window.agents', label: 'keys-cmd-agents', group: 'actions', icon: 'panelLeft', context: 'window', keys: ['ctrl+b', 'meta+b', 'ctrl+shift+b'] },
  ...n9.map((i): CommandDef => ({ id: `pane.tab-${i}`, label: 'keys-cmd-tab', args: { n: i }, group: 'go', icon: 'single', context: 'tabs', keys: [`alt+${i}`] })),
  ...n6.map((i): CommandDef => ({ id: `side.place-${i}`, label: 'keys-cmd-side', args: { n: i }, group: 'go', icon: 'panelRight', context: 'side', keys: [`alt+shift+${i}`] })),
  ...PRESETS.map((p): CommandDef => ({ id: `layout.preset-${p}`, label: 'keys-cmd-preset', args: { name: `layout-preset-${p}` }, group: 'actions', icon: 'layout', context: 'window', keys: [] })),
  { id: 'layout.maximize', label: 'keys-cmd-maximize', group: 'actions', icon: 'maximize', context: 'pane', keys: [] },
  { id: 'layout.split-right', label: 'layout-split-right', group: 'actions', icon: 'splitRight', context: 'pane', keys: [] },
  { id: 'layout.split-down', label: 'layout-split-down', group: 'actions', icon: 'splitDown', context: 'pane', keys: [] },
  // t-3729: Ctrl+W closes the pane in focus (a tab is a pane; outside a terminal, which keeps Ctrl+W, and where the browser lets the
  // window have it: the desktop app does). Closing many at once and opening a closed tab again, from the tab's right-click menu too.
  { id: 'layout.close-pane', label: 'layout-close-pane', group: 'actions', icon: 'close', context: 'pane', keys: ['ctrl+w'] },
  { id: 'tabs.close-others', label: 'layout-close-others', group: 'actions', icon: 'close', context: 'tabs', keys: [] },
  { id: 'tabs.close-after', label: 'layout-close-after', group: 'actions', icon: 'close', context: 'tabs', keys: [] },
  { id: 'tabs.close-group', label: 'layout-close-group', group: 'actions', icon: 'close', context: 'tabs', keys: [] },
  { id: 'layout.close-all', label: 'layout-close-all', group: 'actions', icon: 'close', context: 'window', keys: [] },
  { id: 'layout.reopen', label: 'layout-reopen', group: 'actions', icon: 'history', context: 'window', keys: ['ctrl+shift+t'] },
  // t-4565: from a terminal to its typing OK bar (the machine asks for the owner's OK). A key no terminal program can receive
  // (strokes.ts reachesPastTerminal); it moves the keyboard to the bar, never answers it (Allow stays a press of its own).
  // t-6414: the window's notice ("Agora was updated", or that a newer version is available) sits after the panes, where Tab cannot reach it past a terminal that keeps Tab.
  { id: 'notice.focus', label: 'keys-cmd-notice', group: 'go', icon: 'download', context: 'anywhere', keys: [], movesFocus: true },
  { id: 'typing.focus-bar', label: 'keys-cmd-typing-bar', group: 'go', icon: 'keyboard', context: 'pane', keys: ['ctrl+shift+x', 'shift+meta+x'], movesFocus: true },
  { id: 'layout.move-out', label: 'layout-move-out', group: 'actions', icon: 'move', context: 'pane', keys: [] },
  { id: 'agent.copy-name', label: 'agent-copy-name', group: 'actions', icon: 'copy', context: 'pane', keys: [] },
  { id: 'layout.reset', label: 'layout-reset', group: 'actions', icon: 'layout', context: 'window', keys: [] },
  { id: 'agent.mute-sounds', label: 'keys-cmd-mute-agent', group: 'actions', icon: 'volume', context: 'pane', keys: [] },
];

// ---- Plugins' commands (ADR-0114 Amendment B, B6) ---------------------------------------------------------------------------------

/** A plugin command's full id: `plugin.<plugin id>.<command id>`, like a panel's. No built-in id starts with `plugin.`, so a plugin
 *  command can never stand in for one of the window's. */
export const pluginCommandId = (plugin: string, command: string) => `plugin.${plugin}.${command}`;
export const isPluginCommandId = (id: string) => id.startsWith('plugin.');

let pluginDefs: readonly CommandDef[] = [];
const pluginListeners = new Set<() => void>();
/** The commands of the plugins loaded now that the person allowed `commands.add` (set by the plugin layer, `plugins/commands.ts`). */
export function setPluginCommands(defs: readonly CommandDef[]): void {
  pluginDefs = defs.filter((d) => isPluginCommandId(d.id) && !!d.plugin);
  pluginListeners.forEach((l) => l());
}
export const subscribePluginCommands = (l: () => void) => { pluginListeners.add(l); return () => { pluginListeners.delete(l); }; };
/** Every command this window has now: its own, then the loaded plugins'. */
export const allCommands = (): readonly CommandDef[] => (pluginDefs.length === 0 ? COMMANDS : [...COMMANDS, ...pluginDefs]);

export const commandById = (id: string): CommandDef | undefined => COMMANDS.find((c) => c.id === id) ?? pluginDefs.find((c) => c.id === id);

// A command's arguments that name a message (`language-tr`, `layout-preset-2x2`) are that message's words.
export const MESSAGE_ARGS = new Set(['name']);

// ---- What no keybinding may have --------------------------------------------------------------------------------------------------

/** Why a key is fixed: the reason is shown beside it in Settings > Keyboard and when a file asks for it. */
export type FixedReason = 'safe-mode' | 'navigation' | 'terminal' | 'editing';

/**
 * Keys no binding may use, as a stroke of any chord. No such list existed before this rung; this is it. Fixed because something the
 * person relies on needs them:
 * - `safe-mode`: the safe-mode key (ADR-0114, docs/ux/plugins.md), heard by the window before anything else, with Ctrl or ⌘;
 * - `navigation`: moving through the window by keyboard (Tab, Shift+Tab, Esc, Enter, Space and the arrows: focus, dialogs, lists, menus);
 * - `terminal`: a terminal's copy, find and paste (terminal-fidelity.md), so a terminal always has them;
 * - `editing`: cut, copy, paste, select all, undo and redo in a text field.
 */
export const FIXED_KEYS: readonly { keys: string; reason: FixedReason }[] = [
  { keys: 'ctrl+alt+shift+s', reason: 'safe-mode' }, { keys: 'alt+shift+meta+s', reason: 'safe-mode' },
  ...['tab', 'shift+tab', 'escape', 'enter', 'space', 'up', 'down', 'left', 'right'].map((keys) => ({ keys, reason: 'navigation' as const })),
  ...['ctrl+shift+c', 'ctrl+insert', 'ctrl+shift+f', 'ctrl+shift+v', 'shift+insert', 'meta+c', 'meta+f', 'meta+v'].map((keys) => ({ keys, reason: 'terminal' as const })),
  ...['ctrl+a', 'ctrl+c', 'ctrl+v', 'ctrl+x', 'ctrl+z', 'ctrl+y', 'ctrl+shift+z', 'meta+a', 'meta+x', 'meta+z', 'shift+meta+z'].map((keys) => ({ keys, reason: 'editing' as const })),
];
const FIXED = new Map<string, FixedReason>(FIXED_KEYS.map((f) => [strokeText((parseBinding(f.keys) as Binding)[0] as Stroke), f.reason]));
/** Why a stroke is fixed, or undefined when a binding may use it. */
export const fixedReason = (s: Stroke): FixedReason | undefined => FIXED.get(strokeText(s));

/**
 * Commands no keybinding may name: answering a request (Allow, Deny, Allow always) is done by hand on its card, after the card has been
 * on screen long enough to read (T44, docs/ux/approvals.md), and never from a key bound in a file or from the palette. A file that names
 * one of these is refused, so a shared keybindings file cannot pose as one that answers for you.
 */
export const NEVER_COMMAND = /^(request|approval|approve|deny|allow)(\.|$)/;
