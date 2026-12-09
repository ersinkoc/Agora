// ADR-0048 Amendment E (t-4082): in the Windows desktop app the shell's top bar is the window's title bar. The window keeps the system's
// own title bar until the page claims the frame (`window_frame`); the app answers true only where it took the frame away (Windows), and
// gives it back when a page loads without claiming it. So the page draws its own minimize, maximize and close buttons only once the app
// said yes: in a browser, on a Mac or Linux, or in an app built before this, the claim is refused or answered false and nothing changes.
import { createContext, useEffect, useState } from 'react';
import { shellInvoke } from './desktopNotify';

type Invoke = NonNullable<ReturnType<typeof shellInvoke>>;

export const WindowFrame = createContext(false);

/** Claim the window's frame for the page (`own`), or give it back; resolves to whether the page now draws the frame. */
export async function claimFrame(own: boolean, w: unknown = typeof window !== 'undefined' ? window : undefined): Promise<boolean> {
  const invoke = shellInvoke(w);
  if (!invoke) return false;
  try {
    return (await invoke('window_frame', { own })) === true && own;
  } catch {
    return false;
  }
}

/** Whether the page draws the window's frame: claimed while the component that calls it is mounted, given back when it unmounts. */
export function useOwnFrame(w: unknown = typeof window !== 'undefined' ? window : undefined, enabled = true): boolean {
  const [own, setOwn] = useState(false);
  useEffect(() => {
    setOwn(false);
    if (!enabled || !shellInvoke(w)) return undefined;
    let live = true;
    void claimFrame(true, w).then((yes) => { if (live) setOwn(yes); });
    return () => {
      live = false;
      void claimFrame(false, w);
    };
  }, [w, enabled]);
  return enabled && own;
}

export type WindowAction = 'minimize' | 'toggle_maximize' | 'close';

/** One of the window's own three actions, through Tauri's window commands (the app grants exactly these to the tunnel's page). */
export function windowAction(action: WindowAction, w: unknown = typeof window !== 'undefined' ? window : undefined): void {
  const invoke: Invoke | undefined = shellInvoke(w);
  if (!invoke) return;
  void Promise.resolve(invoke(`plugin:window|${action}`, {})).catch(() => undefined);
}

/** Whether the window fills the screen's work area now, so the middle button shows Restore: read from the page's own geometry. */
export const looksMaximized = (w: Pick<Window, 'outerWidth' | 'outerHeight' | 'screen'>): boolean =>
  w.outerWidth >= w.screen.availWidth - 1 && w.outerHeight >= w.screen.availHeight - 1;
