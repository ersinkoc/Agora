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
