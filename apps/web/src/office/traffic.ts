// Traffic's pure parts (t-3115, Office audit round 3, gap 14): where a message went, in the person's words rather than the scene's
// props, and how much of Traffic is new since the pane was last open.
import type { MessageModel } from '../net/view';
import type { OfficeChange } from './changes';
import { officeMessageKey } from './model';

/** The heading of a message: the channel it was posted to, the one machine it stayed in, or the machines it went between. */
export type MessageWhere =
  | { key: 'office-route-channel' }
  | { key: 'office-route-in'; machine: string }
  | { key: 'office-route-between'; from: string; to: string };

/**
 * `from` and `to` are the machines' names where the sender and the recipient work (the sender's may come from `via`, a message
 * relayed from another machine). A channel post says so; otherwise the heading needs both machines, and says nothing when one is
 * unknown (a recipient that left, a sender outside the Office) rather than guess.
 */
export function messageWhere(message: Pick<MessageModel, 'to'>, from?: string, to?: string): MessageWhere | undefined {
  if (message.to.startsWith('#')) return { key: 'office-route-channel' };
  if (!from || !to) return undefined;
  return from === to ? { key: 'office-route-in', machine: from } : { key: 'office-route-between', from, to };
}

/** Every item Traffic lists, by a key that stays the same while the item is listed: its messages and its changes. */
export function trafficKeys(messages: readonly MessageModel[], changes: readonly OfficeChange[]): string[] {
  return [...messages.map(officeMessageKey), ...changes.map((change) => `change:${change.key}`)];
}

/** How many of `keys` the person has not seen in an open Traffic pane: the tab's badge, which drops to 0 when the pane opens. */
export function unseenCount(keys: readonly string[], seen: ReadonlySet<string>): number {
  let count = 0;
  for (const key of new Set(keys)) if (!seen.has(key)) count++;
  return count;
}
