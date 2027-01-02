// The window's entry (t-6575). It draws what every page needs first: the safe-mode key, the theme and the chosen language. A browser
// with no session then gets the sign-in screen from this small chunk alone; the window is a chunk of its own, loaded in idle time once
// the form is drawn and shown when the sign-in stored its session. A browser with a session (or a page the window draws without one)
// loads the window at once. Measured in docs/reviews/2026-12-12-sign-in-entry-and-first-render.md.
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './design/app.css';
import { initTheme } from './themes/store';
import { installDialogKeys } from './keys/dialogKeys';
import { keepTyped } from './keys/keepTyped';
import { installSafeKey } from './plugins/safe';
import { installDesktopStillPage } from './net/desktopShell';
import { installDesktopZoom } from './net/desktopZoom';
import { IS_MAC } from './keys/strokes';
import { installPreloadErrorHandler, quietly } from './net/preloadError';
import { languageReady } from './i18n';
import { hubConnection } from './net/session';
import { PHONE_QUERY } from './phone/width';
import { opensBoard } from './shell/opensBoard';
import { SignInRoot, signInFirst, WindowMissing } from './signInRoot';
import { openWindow } from './windowStart';

// The safe-mode key is heard before anything else on the page (ADR-0114); then the theme.
installSafeKey();
installDialogKeys(window);
// Before React, and before any other listener for what is typed (t-18744).
keepTyped(window);
// A lazy part's styles dropped while the page is leaving are no error (t-5385).
installPreloadErrorHandler();
initTheme();
// Inside the desktop app: the zoom keys a native accelerator cannot carry (ADR-0048 Amendment C), on the sign-in screen too.
installDesktopZoom(IS_MAC);
installDesktopStillPage();

// The window's chunk, fetched once; a fetch that failed (the network, or a hub updated meanwhile) is tried again at the next call.
let windowChunk: Promise<typeof import('./windowMain')> | undefined;
const loadWindow = () => {
  // The parts the window opens at (`prepareWindow` waits for them) are asked for beside its chunk, not after it: a round trip less.
  if (!windowChunk) {
    if (window.matchMedia?.(PHONE_QUERY).matches) void quietly(() => import('./phone/Phone')).catch(() => {});
    if (opensBoard(window.location.hash)) void quietly(() => import('./shell/boardProject')).catch(() => {});
  }
  return (windowChunk ??= import('./windowMain').catch((error: unknown) => { windowChunk = undefined; throw error; }));
};

// The first paint waits for the chosen language's messages (t-6517), so a window in Turkish never shows English first.
const root = document.getElementById('root');
if (root) {
  const view = createRoot(root);
  const session = hubConnection() !== undefined;
  // A window without a session also waits for the demo data it shows (t-10828; `prepareWindow`). Asked anew: the sign-in may have stored one.
  const showWindow = () => openWindow(async () => {
    const [w] = await Promise.all([loadWindow().then((w) => w.prepareWindow(hubConnection() !== undefined).then(() => w)), languageReady()]);
    return w;
  }, (w) => {
    w.startWindow();
    view.render(<StrictMode><w.WindowNet><w.App /></w.WindowNet></StrictMode>);
  }, (state, again) => view.render(<StrictMode><WindowMissing state={state} again={again} /></StrictMode>));
  if (signInFirst(window.location.hash, session, import.meta.env.DEV)) {
    // A prefetch that fails says nothing: the sign-in tries again, and says it then.
    void languageReady().then(() => view.render(<StrictMode><SignInRoot onSignedIn={showWindow} prefetch={() => void loadWindow().catch(() => {})} /></StrictMode>));
  } else showWindow();
}
