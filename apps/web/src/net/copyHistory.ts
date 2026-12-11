// t-6188: the copies made in this window, newest first, for the Clipboard tab. Kept in memory only, for this window's session: never in
// localStorage, never sent anywhere by this module (ADR-0164; sending to the person's other devices is net/sharedClipboard.ts's).
// A lock, a sign-out and turning "Keep a history of copies" off empty it.
import { looksSecret } from './secretText';

export const MAX_COPIES = 50;

export interface CopyItem {
  readonly id: number;
  readonly text: string;
  /** When it was copied (this window's clock). */
  readonly at: number;
  /** Where it was copied: the pane's name, with its machine when known. */
  readonly source?: string;
  readonly machine?: string;
  readonly secret: boolean;
  /** It came from the person's other devices (t-6188 step 4): it is not sent back. */
  readonly shared?: boolean;
}

export interface CopyHistoryState {
  readonly items: readonly CopyItem[];
  /** "Keep a history of copies": on for each new window session. */
  readonly keep: boolean;
}

type Listener = () => void;
type Recorded = (item: CopyItem) => void;

export function createCopyHistory(now: () => number = Date.now) {
  let state: CopyHistoryState = { items: [], keep: true };
  let next = 1;
  const listeners = new Set<Listener>();
  const recorded = new Set<Recorded>();
  const set = (value: CopyHistoryState) => { state = value; for (const listener of [...listeners]) listener(); };
  return {
    subscribe(listener: Listener): () => void { listeners.add(listener); return () => { listeners.delete(listener); }; },
    state: (): CopyHistoryState => state,
    /** Called for each copy recorded (the tab's send step listens). */
    onRecord(listener: Recorded): () => void { recorded.add(listener); return () => { recorded.delete(listener); }; },
    /** A copy the person made in this window. The same text copied again moves to the top instead of being listed twice. */
    record(text: string, where?: { source?: string; machine?: string; shared?: boolean }): void {
      if (!state.keep || !text) return;
      const item: CopyItem = { id: next++, text, at: now(), source: where?.source, machine: where?.machine, secret: looksSecret(text),
        ...(where?.shared ? { shared: true } : {}) };
      const items = [item, ...state.items.filter((x) => x.text !== text)].slice(0, MAX_COPIES);
      set({ ...state, items });
      for (const listener of [...recorded]) listener(item);
    },
    remove(id: number): void { set({ ...state, items: state.items.filter((x) => x.id !== id) }); },
    clear(): void { if (state.items.length) set({ ...state, items: [] }); },
    setKeep(keep: boolean): void { set({ items: keep ? state.items : [], keep }); },
  };
}

export type CopyHistory = ReturnType<typeof createCopyHistory>;

/** The window's one history. */
export const copyHistory = createCopyHistory();
