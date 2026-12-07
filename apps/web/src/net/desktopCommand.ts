// The desktop app's menu runs a few of the window's commands (apps/desktop/src-tauri/src/menu.rs, t-3844). On a Mac its File menu holds
// Close Pane (⌘W) and Reopen Closed Tab (⇧⌘T), and its app menu Settings… (⌘,): a menu key is the menu's before the page sees it, so
// the app calls `window.__agoraCommand(id)` instead, as it calls `__agoraDrop` on a drop. Only the ids below run, and only through the
// window's own command handlers (keys/registry.ts), so the menu does what the same command does from the palette, and nothing else.
import { runCommand } from '../keys/registry';
import { inDesktopApp } from './desktopNotify';

export const DESKTOP_COMMANDS: readonly string[] = ['layout.close-pane', 'layout.reopen', 'go.settings'];

/** Runs one of the menu's commands; false for any other id, or when the command has no handler on screen or cannot act now. */
export function desktopCommand(id: unknown, run: (id: string) => boolean = runCommand): boolean {
  return typeof id === 'string' && DESKTOP_COMMANDS.includes(id) && run(id);
}

interface CommandWindow { __agoraCommand?: (id: unknown) => boolean }

// Inside the desktop app only: the function its menu calls.
export function installDesktopCommands(w: (Window & CommandWindow) | undefined = typeof window !== 'undefined' ? window : undefined): void {
  if (!w || !inDesktopApp(w)) return;
  w.__agoraCommand = (id: unknown) => desktopCommand(id);
}
