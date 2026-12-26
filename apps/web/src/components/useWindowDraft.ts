import { useLayoutEffect, useRef } from 'react';
import { type draftBusy, draftMoved, draftsCleared, keepDraft, registerReloadDraft } from '../net/reloadDrafts';

/** An open form's words for a page that goes away (net/reloadDrafts.ts). Put before `useWindowDraft`, which keeps them once it is closed. */
export function useLeavingDraft(key: string | undefined, read: (leaving: boolean) => object | typeof draftBusy | undefined) {
  const latest = useRef(read);
  useLayoutEffect(() => { latest.current = read; });
  useLayoutEffect(() => {
    if (!key) return;
    const stop = registerReloadDraft(key, (leaving) => latest.current(leaving));
    return () => { stop(); draftMoved(); };
  }, [key]);
}

// Only the last committed render owns the words. A change of scope leaves the old editor
// before the new one takes its place. Lock or sign-out wins even during unmount.
export function useWindowDraft(scope: string, leave: () => { key: string; value: unknown } | undefined) {
  const latest = useRef(leave);
  useLayoutEffect(() => { latest.current = leave; });
  useLayoutEffect(() => {
    const era = draftsCleared();
    return () => {
      const draft = latest.current();
      if (draft && era === draftsCleared()) keepDraft(draft.key, draft.value);
    };
  }, [scope]);
}
