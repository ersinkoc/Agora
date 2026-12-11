// t-6183 (M7.3): a machine whose certificate ended while it was offline cannot connect again until it joins again. The hub says when each
// machine's newest certificate ends (`NodeSnapshot.cert_ends_at_ms`), in a snapshot only: a machine that renewed after this window's
// snapshot still holds the old end here. So the window shows "Needs to join again" only for an end at or before its latest snapshot, which
// the hub sent after that end, and asks for one fresh snapshot when an end it holds passes after it (`net/live.ts`).
import type { NodeV, View } from './view';

/** The once-per-end key of a machine's lapse check. */
export const lapseKey = (id: string, endMs: number) => `${id}@${endMs}`;

/** The end of `n`'s certificate when `n` is offline and was last heard from before that end. A machine heard from after the end this
 * window holds renewed since (an ended certificate cannot connect), so that end is stale and says nothing. */
function endedOffline(n: NodeV): number | undefined {
  const end = n.certEndsMs ?? 0;
  return !n.online && !n.forgotten && end > 0 && n.lastEventMs < end ? end : undefined;
}

/** When `n`'s certificate ended, when the window may say so: offline since before the end, and the end the hub's word after it. */
export function certEnded(n: NodeV, snapshotAtMs: number | undefined): number | undefined {
  const end = endedOffline(n);
  return end !== undefined && end <= (snapshotAtMs ?? 0) ? end : undefined;
}

/** What the lapse check does now (`net/live.ts`): the machines whose end, held from an older snapshot, has passed (`due`: ask for a fresh
 * snapshot once, unless already asked for that end), and when the next such end comes (`nextAt`), for a timer. */
export function lapseDue(v: View, now: number, asked: ReadonlySet<string>): { due: string[]; nextAt?: number } {
  const due: string[] = [];
  let nextAt: number | undefined;
  for (const [id, n] of v.nodes) {
    const end = endedOffline(n);
    if (end === undefined || end <= (v.snapshotAtMs ?? 0) || asked.has(lapseKey(id, end))) continue;
    if (end <= now) due.push(lapseKey(id, end));
    else nextAt = Math.min(nextAt ?? end, end);
  }
  return nextAt === undefined ? { due } : { due, nextAt };
}
