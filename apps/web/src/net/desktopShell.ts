// The one way to the desktop app, present only inside it: Tauri's own `invoke`, which its shell puts in the page's top frame (never in a
// frame of a plugin, which is opaque and has none). Its own module (t-6575), so the window's entry can ask for a zoom step on the sign-in
// screen without the window's notification code.
export type Invoke = (cmd: string, args: Record<string, unknown>) => Promise<unknown>;
interface ShellWindow { isTauri?: unknown; __TAURI_INTERNALS__?: { invoke?: unknown } }
export const shellInvoke = (w: unknown): Invoke | undefined => {
  if (!w || typeof w !== 'object') return undefined;
  const s = w as ShellWindow;
  const invoke = s.__TAURI_INTERNALS__?.invoke;
  return s.isTauri === true && typeof invoke === 'function' ? (invoke as Invoke) : undefined;
};

/** This page runs inside the desktop app (any version). */
export const inDesktopApp = (w: unknown = typeof window !== 'undefined' ? window : undefined): boolean => shellInvoke(w) !== undefined;

/** Inside the desktop app the page does not move past its edges: macOS bounces it even when it has nothing to scroll, and shows the app's
 *  own ground behind it, which follows the system and not a saved theme (t-12496). In a browser the bounce is the browser's, with the
 *  pull that reloads the page on a phone, and stays. Lists inside the page are not touched. */
export function installDesktopStillPage(w: Window | undefined = typeof window !== 'undefined' ? window : undefined): void {
  if (w && inDesktopApp(w)) w.document.documentElement.style.setProperty('overscroll-behavior', 'none');
}
