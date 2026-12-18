// ADR-0155 Amendment B (t-10723): a give the hub carried for a project's leader that the target machine refused until the owner allows
// typing there (`approval.grant_required`). Only the hub writes the event, to the owner's full windows only; the view keeps it as a
// notice for Needs you, never as state the snapshot restates. Pure, but for the window's dismissals (kept for the window's life).
import type { agora } from '../gen/agora.js';
import { foldProjectId } from '../terminal/typingGrant';

export const GRANT_REQUIRED = 'approval.grant_required';
/** A notice older than this is not shown: a grant lasts an hour, and the leader has given again or moved on by then. */
export const GIVE_REFUSAL_SHOWN_MS = 60 * 60 * 1000;

/** One refused give. `agentId` is the target as its machine names it (no machine prefix). */
export interface GiveRefusalV { projectId: string; node: string; agentId: string; taskId: string; code: string; atMs: number }

/** Notice key (`giveRefusalKey`) -> the last refusal said for it. */
export type GiveRefusals = Map<string, GiveRefusalV>;

/** Project (folded, as the hub keys it), machine, agent and task: one notice each. */
export function giveRefusalKey(r: Pick<GiveRefusalV, 'projectId' | 'node' | 'agentId' | 'taskId'>): string {
  return [foldProjectId(r.projectId), r.node, r.agentId, r.taskId].join('\u0000');
}

/** The hub's `TeamGiveRefused` at `atMs`: kept, a newer one for the same key replacing it. One from another producer, or with an id
 *  missing, changes nothing. */
export function applyTeamGiveRefused(map: GiveRefusals, producer: string, e: agora.v1.ITeamGiveRefused, atMs: number): void {
  if (producer !== 'hub' || !e.projectId || !e.taskId || !e.nodeId || !e.agentId) return;
  const r: GiveRefusalV = { projectId: e.projectId, node: e.nodeId, agentId: e.agentId, taskId: e.taskId, code: e.code ?? '', atMs };
  const key = giveRefusalKey(r);
  const held = map.get(key);
  if (!held || held.atMs <= atMs) map.set(key, r);
}

/** Notice key -> when the refusal dismissed was said: that one, and every replay of it, stays hidden; a later refusal of the same give
 *  (the leader gave it again after the hub's ten minutes) is shown (agent-249's review). */
export type GiveDismissals = ReadonlyMap<string, number>;

/** What Needs you shows, newest first: not dismissed, not older than an hour, its agent known to the window (`known`, as
 *  `<machine>/<agent>`), and not one whose machine lists a live grant covering the agent (`covered`). */
export function giveNotices(map: GiveRefusals | undefined, o: { now: number; dismissed: GiveDismissals; known: (id: string) => boolean;
  covered: (r: GiveRefusalV) => boolean }): GiveRefusalV[] {
  const out: GiveRefusalV[] = [];
  for (const [key, r] of map ?? []) {
    if (r.atMs <= (o.dismissed.get(key) ?? -Infinity) || o.now - r.atMs > GIVE_REFUSAL_SHOWN_MS || !o.known(`${r.node}/${r.agentId}`) || o.covered(r)) continue;
    out.push(r);
  }
  return out.sort((a, b) => b.atMs - a.atMs);
}

// What this window was told to stop showing, for its life, so a replayed event or a new snapshot does not bring it back.
const dismissed = new Map<string, number>();
let snapshot: GiveDismissals = new Map();
const listeners = new Set<() => void>();

export function dismissGiveRefusal(r: GiveRefusalV): void {
  const key = giveRefusalKey(r);
  if ((dismissed.get(key) ?? -Infinity) >= r.atMs) return;
  dismissed.set(key, r.atMs);
  snapshot = new Map(dismissed);
  for (const l of listeners) l();
}
export const dismissedGiveRefusals = (): GiveDismissals => snapshot;
export function subscribeGiveRefusals(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
