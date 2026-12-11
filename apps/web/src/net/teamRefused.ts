// ADR-0174, the window's side of a machine that refuses the hub's team of a shared project: it keeps a newer team (a higher version)
// than the hub states, so it acts on its own copy until the hub's versions pass it or its owner runs `agora team reset-kept` there.
// Only the owner's full window receives it: the shared team's `refused_by` in the snapshot, and the hub's `TeamStatementRefused`
// events after it. Pure.
import type { agora } from '../gen/agora.js';
import { foldProjectId } from '../terminal/typingGrant';

/** One machine's refusal of one shared project's team. Versions are uint64 as decimal text (they can be above 2^53). */
export interface TeamRefusalV { projectId: string; node: string; kept: string; hub: string; sinceMs: number }

/** Shared project id (folded, `foldProjectId`, as the hub keys it) -> machine id -> its refusal. */
export type TeamRefusals = Map<string, Map<string, TeamRefusalV>>;

const text = (x: { toString(): string } | number | null | undefined): string => {
  if (x === null || x === undefined) return '0';
  try {
    const v = BigInt(x.toString());
    return v >= 0n ? v.toString() : '0';
  } catch {
    return '0';
  }
};
const ms = (x: { toString(): string } | number | null | undefined): number => (x === null || x === undefined ? 0 : Number(x.toString()));

/** The snapshot's shared team row (no writer) states its refusing machines whole: they replace what the window held for it. */
export function keepRefusedBy(map: TeamRefusals, row: agora.v1.IProjectTeam): void {
  if (row.localBoardNodeId || !row.projectId) return;
  const nodes = new Map<string, TeamRefusalV>();
  for (const r of row.refusedBy ?? []) {
    if (!r.nodeId) continue;
    nodes.set(r.nodeId, { projectId: row.projectId, node: r.nodeId, kept: text(r.keptVersion), hub: text(r.hubVersion), sinceMs: ms(r.sinceMs) });
  }
  const key = foldProjectId(row.projectId);
  if (nodes.size > 0) map.set(key, nodes);
  else map.delete(key);
}

/** The hub's `TeamStatementRefused` at `atMs`: a refusal replaces the machine's last one (its time kept when the versions are the same), a
 *  cleared one removes it. Only the hub writes it; one from another producer changes nothing. */
export function applyTeamStatementRefused(map: TeamRefusals, producer: string, e: agora.v1.ITeamStatementRefused, atMs: number): void {
  if (producer !== 'hub' || !e.projectId || !e.nodeId) return;
  const key = foldProjectId(e.projectId);
  const nodes = map.get(key);
  if (e.cleared) {
    nodes?.delete(e.nodeId);
    if (nodes && nodes.size === 0) map.delete(key);
    return;
  }
  const kept = text(e.keptVersion);
  const hub = text(e.hubVersion);
  const held = nodes?.get(e.nodeId);
  const sinceMs = held && held.kept === kept && held.hub === hub ? held.sinceMs : atMs;
  const next = nodes ?? new Map<string, TeamRefusalV>();
  next.set(e.nodeId, { projectId: e.projectId, node: e.nodeId, kept, hub, sinceMs });
  map.set(key, next);
}

/** The shared projects whose team machine `node` refuses, by project id. */
export function refusedOnMachine(map: TeamRefusals | undefined, node: string): TeamRefusalV[] {
  const out: TeamRefusalV[] = [];
  for (const nodes of map?.values() ?? []) {
    const r = nodes.get(node);
    if (r) out.push(r);
  }
  return out.sort((a, b) => a.projectId.localeCompare(b.projectId));
}

/** The machines refusing shared project `projectId`'s team (any spelling the hub folds alike), by machine id. */
export function refusedByMachines(map: TeamRefusals | undefined, projectId: string): TeamRefusalV[] {
  return [...(map?.get(foldProjectId(projectId))?.values() ?? [])].sort((a, b) => a.node.localeCompare(b.node));
}

/** The command its owner runs on the machine, with its local service stopped, to take the hub's team again (ADR-0174 decision 4); the
 *  machine folds the id as the hub does. */
export const resetKeptCommand = (projectId: string): string => `agora team reset-kept ${projectId}`;
