// t-18871: which board has the draft of a new flow open in this window, so that the page that holds the draft stays while the board's machine
// is away. It holds no words of the draft and sends nothing.
import { useSyncExternalStore } from 'react';

/** The draft of the board's first flow, or of a flow beside the ones in force. A draft that changes a flow needs no word here: that flow
 *  itself keeps its page (`FlowSource.lastKnown`). */
export type NewFlowDraft = 'first' | 'beside';

const open = new Map<string, NewFlowDraft>();
const listeners = new Set<() => void>();
const tell = () => listeners.forEach((l) => l());
const subscribe = (l: () => void) => { listeners.add(l); return () => void listeners.delete(l); };

/** Says that `key`'s draft is open, until the returned function is called. */
export function holdDraft(key: string, kind: NewFlowDraft): () => void {
  open.set(key, kind);
  tell();
  return () => { open.delete(key); tell(); };
}

export const useOpenDraft = (key: string | undefined): NewFlowDraft | undefined =>
  useSyncExternalStore(subscribe, () => (key === undefined ? undefined : open.get(key)), () => undefined);
