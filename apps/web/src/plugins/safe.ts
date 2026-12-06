// Safe mode (ADR-0114 decision 4; docs/ux/plugins.md, "Safe mode"): the window opens with no plugins and the built-in theme. Two ways in,
// neither of which a plugin, a theme or a keybinding can change:
// - `?safe` in the address (`https://hub/?safe#/…`);
// - the safe-mode key, Ctrl+Alt+Shift+S (⌘⌥⇧S on a Mac), heard first by the window itself before anything else on the page, which
//   reopens the window with `?safe`. A key pressed while a plugin's frame has the keyboard goes to the frame, not the window, so the
//   frame's loader (`public/plugin-frame.js`), the window's own code, hears it there before the plugin and tells the window
//   (`safe-key`, `safeKeyFromFrame`; t-2922).
export const isSafe = (search: string): boolean => new URLSearchParams(search).has('safe');
export const SAFE: boolean = typeof location !== 'undefined' && isSafe(location.search);

/** The safe-mode key: Ctrl (⌘ on a Mac) + Alt + Shift + S, by the key's place, so a keyboard layout cannot move it. */
export const isSafeKey = (e: Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'>): boolean =>
  e.code === 'KeyS' && e.altKey && e.shiftKey && (e.ctrlKey || e.metaKey);

/** The address of this window in safe mode: the same page and route, with `safe` added. */
export function safeAddress(href: string): string {
  const u = new URL(href);
  u.searchParams.set('safe', '');
  return u.href.replace(/([?&])safe=(?=&|#|$)/, '$1safe');
}
/** The address of this window out of safe mode. */
export function unsafeAddress(href: string): string {
  const u = new URL(href);
  u.searchParams.delete('safe');
  return u.href;
}

/** Listens for the safe-mode key on the window, in the capture phase, before any handler of the page's own. Called once, at start. */
export function installSafeKey(w: Window = window): void {
  w.addEventListener('keydown', (e) => {
    if (!isSafeKey(e)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    w.location.assign(safeAddress(w.location.href));
  }, { capture: true });
}

/** t-2922: the safe-mode key pressed while a plugin's frame had the keyboard, as the frame's loader tells it (`safe-key`). The window
 *  acts only while it has the person's transient activation (the key press in the frame gives it to the window too, and a plugin cannot
 *  make one) and while the keyboard is in that frame or on nothing of the window's (`holds`), so a plugin that sends the message with no
 *  input of the person's behind it, or after a click on one of the window's controls, changes nothing. What remains (agent-192's
 *  review): a plugin can reload the window into safe mode during the few seconds after the person's own key press or click in its frame,
 *  or after a click on the page itself; the window then opens with the plugins off, and any unsaved state in the window is lost. Where
 *  the browser cannot say (no `navigator.userActivation`), nothing happens: the key outside the frame and the address still work. */
export function safeKeyFromFrame(holds: boolean, w: Window = window): boolean {
  if (!holds || w.navigator.userActivation?.isActive !== true) return false;
  w.location.assign(safeAddress(w.location.href));
  return true;
}
