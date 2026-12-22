import { nameNetworkDeath } from './e2e-network.mjs';

// The browser engine of the real-browser scripts that start their own browser (the others go through browser-harness.mjs, which
// reads the same variables). Chromium by default; E2E_ENGINE=webkit runs Playwright's WebKit instead, the engine of the desktop app
// on macOS (WEBKIT names its executable, else Playwright's own from PLAYWRIGHT_BROWSERS_PATH). A step that needs CDP checks `engine`
// and runs in Chromium only, or does the same another way in WebKit.
export const engine = process.env.E2E_ENGINE === 'webkit' ? 'webkit' : 'chromium';

// Starts the browser from the script's playwright-core. `chromium` holds the script's Chromium options (executable, switches);
// WebKit takes none of them.
export function launch(pw, chromium) {
  return engine === 'webkit'
    ? pw.webkit.launch(process.env.WEBKIT ? { executablePath: process.env.WEBKIT } : {})
    : pw.chromium.launch(chromium).then(nameNetworkDeath);
}
