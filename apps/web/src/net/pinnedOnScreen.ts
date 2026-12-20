// t-11727 (docs/ux/agent-chat.md F14): the requests pinned above the composer of a chat that is on screen now, by attention key (a
// request's id). While one is there the person already sees it where it can be answered, so the floating "Needs you" card does not open
// over the page for it, and the corner banner does not count it; it still counts everywhere else (Home, the tab title, the badge).
// Memory only, counted per card drawn: the same request pinned in two panes stays counted until both are gone.
const counts = new Map<string, number>();
let version = 0;
const listeners = new Set<() => void>();
const emit = () => { version += 1; for (const l of listeners) l(); };

export const pinnedOnScreen = {
  /** A pinned request is on screen. The returned function says it is gone; each call counts once, however often its release runs. */
  show(key: string): () => void {
    counts.set(key, (counts.get(key) ?? 0) + 1);
    emit();
    let done = false;
    return () => {
      if (done) return;
      done = true;
      const n = (counts.get(key) ?? 1) - 1;
      if (n > 0) counts.set(key, n); else counts.delete(key);
      emit();
    };
  },
  has: (key: string): boolean => counts.has(key),
  /** Moves whenever a pinned request comes or goes (`useSyncExternalStore`'s snapshot). */
  version: (): number => version,
  subscribe(l: () => void): () => void { listeners.add(l); return () => { listeners.delete(l); }; },
};
