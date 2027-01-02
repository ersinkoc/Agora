// The window, as a chunk of its own (t-6575): what only the window needs, started when it loads. The entry (`main.tsx`) has already
// heard the safe-mode key and drawn the theme and the language; a browser with no session signed in on the entry's own screen first.
import { initKeptPacks } from './themes/kept';
import { initThemeSync } from './themes/sync';
import { initAgentNamesSync } from './net/agentNamesSync';
import { initAgentLooksSync } from './net/agentLooksSync';
import { initReadMarksSync } from './net/readMarks';
import { initFrameColoursSync } from './net/frameColoursSync';
import { initProjectsSync } from './net/projectsSync';
import { initPresetsSync } from './net/presetsSync';
import { initAccountsSync } from './net/accountsSync';
import { pluginStore } from './plugins/store';
import { publishPluginCommands } from './plugins/commands';
import { installDesktopDrop } from './net/desktopDrop';
import { installDesktopCommands } from './net/desktopCommand';
import { installDesktopSaved } from './net/desktopSaved';
import { prepareGallery } from './GalleryRoute';
import { demoFirst, loadDemo } from './demoData';
import { afterPaint } from './net/afterPaint';
import { preloadPhone } from './phone/DeferredPhone';
import { phoneNow } from './phone/PhoneFrame';
import { preloadBoard } from './shell/DeferredBoard';
import { opensBoard } from './shell/opensBoard';

export { App } from './App';
export { WindowNet } from './components/WindowNet';

// Heard from the moment the kept packs are read, which is when this chunk runs: a browser at its sign-in may have it long before the window
// starts, and another tab can keep a pack meanwhile. Not in the entry: a pack is read with the rules of layouts and keys (about 5.5 kB).
initKeptPacks();

/** What the window's first paint needs beyond its chunk: the parts it opens at (t-15604: a phone's screens, a project's pages), and, for a
 *  window without a session (the demo page, the development page) and the gallery, the demo data, a chunk of its own (t-10828). */
export function prepareWindow(session: boolean): Promise<unknown> {
  return Promise.all([demoOf(session), phoneNow() && preloadPhone(), opensBoard(window.location.hash) && preloadBoard()]);
}

function demoOf(session: boolean): Promise<unknown> {
  const hash = window.location.hash;
  if (hash.startsWith('#/gallery')) return Promise.all([loadDemo(), prepareGallery()]);
  return demoFirst(session, hash) ? loadDemo() : Promise.resolve();
}

/** Starts the window's own parts, once, before its first render. */
export function startWindow(): void {
  initThemeSync();
  initAgentNamesSync();
  initAgentLooksSync();
  initFrameColoursSync();
  initProjectsSync();
  initPresetsSync();
  initAccountsSync();
  initReadMarksSync();
  // The plugins this browser loaded (none in safe mode).
  void pluginStore.start();
  // The commands of the plugins loaded and allowed `commands.add` (ADR-0114 Amendment B), in the palette and Settings > Keyboard.
  publishPluginCommands();
  // Inside the desktop app: a file dropped on a terminal or a chat of an agent on this machine (docs/design/file-drop.md).
  installDesktopDrop();
  installDesktopSaved();
  // Inside the desktop app: the commands its menu runs (Close Pane, Reopen Closed Tab, Settings; t-3844).
  installDesktopCommands();
  // The places this window does not show yet, fetched once it is drawn: opened later, they are there, also while the hub is away.
  afterPaint(() => { void preloadBoard(); void preloadPhone(); });
}
