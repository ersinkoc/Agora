// t-17930: the agents the window's one line says have finished and stand idle (components/IdleNotice.tsx); in memory only.
export interface IdleEntry { readonly agent: string; readonly task?: string }
let shown: readonly IdleEntry[] = [];
const listeners = new Set<() => void>();
const set = (next: readonly IdleEntry[]) => { shown = next; for (const l of [...listeners]) l(); };

export const idleLine = {
  get: (): readonly IdleEntry[] => shown,
  subscribe(l: () => void): () => void { listeners.add(l); return () => { listeners.delete(l); }; },
  /** Joins the line on screen, or is a new one. */
  add(entries: readonly IdleEntry[]): void {
    if (entries.length === 0) return;
    const now = new Set(entries.map((e) => e.agent));
    set([...shown.filter((e) => !now.has(e.agent)), ...entries]);
  },
  /** Only the entries `still` names stay. */
  keep(still: (e: IdleEntry) => boolean): void { if (!shown.every(still)) set(shown.filter(still)); },
  close(): void { if (shown.length > 0) set([]); },
};
