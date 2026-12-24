import { useLayoutEffect, useRef } from 'react';
import { draftsCleared, keepDraft } from '../net/reloadDrafts';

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
