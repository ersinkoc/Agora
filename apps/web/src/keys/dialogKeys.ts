// A button can dismiss a dialog on keydown. Its repeats then have a different target,
// possibly a terminal. Listen before Radix and keep each press inside its own dialog.
export function installDialogKeys(w: Window) {
  // A plugin frame can blur this window and return focus before keyup. If keyup happens
  // in the frame, the next fresh press resets the entry. Never retain a detached dialog.
  const held = new Map<string, WeakRef<Element>>();
  function down(e: KeyboardEvent) {
    if (e.key !== 'Enter' && e.key !== 'Escape' && e.key !== ' ') return;
    const key = e.code || e.key;
    if (e.repeat) {
      const dialog = held.get(key);
      if (dialog && !(e.target instanceof Node && dialog.deref()?.contains(e.target))) {
        e.preventDefault();
        e.stopImmediatePropagation();
      }
      return;
    }
    const dialog = e.target instanceof Element && e.target.closest('[role="dialog"], [role="alertdialog"]');
    if (dialog) held.set(key, new WeakRef(dialog));
    else held.delete(key);
  }
  function up(e: KeyboardEvent) { if (held.size) held.delete(e.code || e.key); }
  w.addEventListener('keydown', down, true);
  w.addEventListener('keyup', up, true);
  return () => {
    w.removeEventListener('keydown', down, true);
    w.removeEventListener('keyup', up, true);
    held.clear();
  };
}
