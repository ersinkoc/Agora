// Whether a "Needs you" list is on screen (the side panel on that subject, or a layout panel of it, ADR-0068), and what it shows. The
// attention toast is hidden meanwhile: it would be a third copy of what the list already shows (redesign PR 4). A list shows everything
// (the side panel's), or only some items, named by their attention keys (the Office's, t-3145: only the rows it draws, of one project
// when one is chosen, and no machine asking to join); the toast is hidden only while every item it counts is in a list on screen.
// Memory only, counted per list drawn, so two lists open at once and one closing still leaves the other counted.
let all = 0;
const some = new Set<ReadonlySet<string>>();
let version = 0;
const listeners = new Set<() => void>();
const emit = () => { version += 1; for (const l of listeners) l(); };

export const needsPanel = {
  /** A list was drawn: every item, or only the items with these keys. The returned function says it is gone. Each call counts once,
   *  however often its release runs. */
  show(keys?: Iterable<string>): () => void {
    const own = keys ? new Set(keys) : undefined;
    if (own) some.add(own); else all += 1;
    emit();
    let done = false;
    return () => { if (done) return; done = true; if (own) some.delete(own); else all -= 1; emit(); };
  },
  isShown: (): boolean => all > 0 || some.size > 0,
  /** Whether the item with this attention key is in a list on screen. */
  covers(key: string): boolean {
    if (all > 0) return true;
    for (const keys of some) if (keys.has(key)) return true;
    return false;
  },
  /** Moves whenever a list comes or goes (`useSyncExternalStore`'s snapshot). */
  version: (): number => version,
  subscribe(l: () => void): () => void { listeners.add(l); return () => { listeners.delete(l); }; },
};
