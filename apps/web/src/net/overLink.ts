// F518993 / F518994: what the window showed over a dropped link. While the link is away a source the window builds only on a live link
// (the flows, the board's edits) is gone, and with it every open dialog that reads it, typed words included. `useHeldOverLink` keeps the
// last live value of this hub connection (a session: a Lock, a sign-out or another person gives another or none) in its away form, with
// nothing it may send; the value of the link's return decides again.
import { useLayoutEffect, useMemo, useRef } from 'react';

// The link's own state decides: a value missing while the link is live (the person may no longer do this) is the answer, and the held one
// goes, so a later drop does not bring it back.
export function useHeldOverLink<T>(live: T | undefined, hub: object | undefined, linkLive: boolean, shown: boolean, away: (held: T) => T): T | undefined {
  // Remembered in a layout effect (render stays pure): the render the link drops in reads the value of the last committed one.
  const held = useRef<{ hub: object; value: T } | undefined>(undefined);
  useLayoutEffect(() => {
    if (!hub) held.current = undefined;
    else if (live !== undefined) held.current = { hub, value: live };
    else if (linkLive) held.current = undefined;
  }, [live, hub, linkLive]);
  const h = live === undefined && hub && !linkLive ? held.current : undefined;
  return useMemo(() => live ?? (hub && shown && h?.hub === hub ? away(h.value) : undefined), [live, hub, shown, h]);
}
