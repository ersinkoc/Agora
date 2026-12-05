// ADR-0048 Amendment B (t-2321): in the desktop app a preview cannot open in its pane. The app reaches the hub through its own loopback
// tunnel, and the hub enters a preview only on its own address and port. So the pane says previews open in the person's browser, and its
// button asks the app to open the hub's own address there. The page passes nothing: the app opens only the hub it remembers.
import { shellInvoke } from './desktopNotify';

/** Asks the desktop app to open the hub's own address in the person's browser. `false` outside the app, or from an app that is
 * older than the command or found nothing to open. `busy` (a second ask within 2 s of the one the app took) counts as opened: the
 * browser is already on its way, and the pane must not say the app could not open it (t-2886, seen on macOS). */
export async function openHubInBrowser(w: unknown = typeof window !== 'undefined' ? window : undefined): Promise<boolean> {
  const invoke = shellInvoke(w);
  if (!invoke) return false;
  try {
    await invoke('open_hub_in_browser', {});
    return true;
  } catch (e) {
    return e === 'busy';
  }
}
