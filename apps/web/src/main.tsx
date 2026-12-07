import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import './design/app.css';
import { initTheme } from './themes/store';
import { initKeptPacks } from './themes/kept';
import { initThemeSync } from './themes/sync';
import { initAgentNamesSync } from './net/agentNamesSync';
import { initProjectsSync } from './net/projectsSync';
import { installSafeKey } from './plugins/safe';
import { pluginStore } from './plugins/store';
import { publishPluginCommands } from './plugins/commands';
import { installDesktopDrop } from './net/desktopDrop';
import { installDesktopZoom } from './net/desktopZoom';
import { installDesktopCommands } from './net/desktopCommand';
import { IS_MAC } from './keys/strokes';

// The safe-mode key is heard before anything else on the page (ADR-0114); then the theme, then the plugins this browser loaded (none in
// safe mode).
installSafeKey();
initTheme();
initKeptPacks();
initThemeSync();
initAgentNamesSync();
initProjectsSync();
void pluginStore.start();
// The commands of the plugins loaded and allowed `commands.add` (ADR-0114 Amendment B), in the palette and Settings > Keyboard.
publishPluginCommands();
// Inside the desktop app: a file dropped on a terminal or a chat of an agent on this machine (docs/design/file-drop.md).
installDesktopDrop();
// Inside the desktop app: the zoom keys a native accelerator cannot carry (ADR-0048 Amendment C).
installDesktopZoom(IS_MAC);
// Inside the desktop app: the commands its menu runs (Close Pane, Reopen Closed Tab, Settings; t-3844).
installDesktopCommands();

const root = document.getElementById('root');
if (root) createRoot(root).render(<StrictMode><App /></StrictMode>);
