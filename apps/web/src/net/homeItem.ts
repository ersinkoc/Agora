// Home's items as its address writes them (t-11053 S5c, ADR-0024 Amendment C). No imports: the address table (placeAddress.ts) runs on
// the sign-in screen's entry, and anything this module imported would be loaded there too.
/** Home's items, as its address writes them after `#/home/`: `needs/<request or pair key>`, `review/<task id>`, `overview`. */
export const HOME_OVERVIEW = 'overview';
export const homeNeedsItem = (key: string) => `needs/${key}`;
export const homeReviewItem = (taskId: string) => `review/${taskId}`;

export type HomeItem = { kind: 'needs'; key: string } | { kind: 'review'; id: string } | { kind: 'overview' };

/** Reads a Home item back. Only the first slash parts it, so a key or task id with its own slashes stays whole. */
export function parseHomeItem(item: string | undefined): HomeItem | undefined {
  if (item === undefined) return undefined;
  if (item === HOME_OVERVIEW) return { kind: 'overview' };
  const at = item.indexOf('/');
  if (at <= 0 || at === item.length - 1) return undefined;
  const head = item.slice(0, at);
  const rest = item.slice(at + 1);
  if (head === 'needs') return { kind: 'needs', key: rest };
  if (head === 'review') return { kind: 'review', id: rest };
  return undefined;
}
