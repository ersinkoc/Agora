// ADR-0155 decision 10 (t-2126): "Start from preset" in a project's Team tab. A role preset is the bundled ready agent (ADR-0096) with a
// role: its kinds, its folder rule, and a first message that tells the agent which role it is meant for and to read the role with
// `team_role` (the role's own instructions come from its board's writer, not from here). It starts through the ordinary signed start.
// A role is never given by the start: the window remembers which agent was started for which role and shows it in the Team tab as
// "Starting" and "Waiting to connect" until the agent is there with its run, and then the owner gives the role (the writer checks it).
// Held in this window's memory only, like a ready agent's first message (readyAgent/instruction.ts).
import { useSyncExternalStore } from 'react';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { bundledPreset, cleanInstruction, type ReadyPreset } from '../readyAgent/presets';
import { sameProject } from '../terminal/typingGrant';
import type { TeamRoleName } from './team';
import { candidateOf, type TeamCandidate } from './teamActions';

/** The role preset for `role`, in the window's language; none without a usable bundled preset (the same rule as "Start Helper"). */
export function rolePreset(role: TeamRoleName, base: ReadyPreset | null = bundledPreset() ?? null): ReadyPreset | undefined {
  if (!base) return undefined;
  return {
    id: `role-${role.replace('_', '-')}`, name: '', bundled: true, role, kinds: [...base.kinds], folder: 'project', settings: [],
    instruction: cleanInstruction(t('team-preset-instruction', { role: t(`team-role-${role}`) })),
  };
}

/** The folders and machines an agent for this board can be started in: the project's folders on connected machines (for a machine's
 *  local board only that machine's). */
export function teamStartChoices<P extends { node: string; projectId: string }, M extends { id: string; online: boolean }>(
  projects: readonly P[], machines: readonly M[], board: { projectId: string; writer?: { id: string } },
): { projects: P[]; machines: M[] } {
  const writer = board.writer?.id;
  const online = machines.filter((m) => m.online && (!writer || m.id === writer));
  const kept = projects.filter((p) => !!board.projectId && sameProject(p.projectId, board.projectId) && online.some((m) => m.id === p.node));
  return { projects: kept, machines: online.filter((m) => kept.some((p) => p.node === m.id)) };
}

/** How long a start waits for its agent before the Team tab forgets it. */
export const ROLE_START_WAIT_MS = 10 * 60_000;

/** An agent started from a role preset for a board (`writer`: the machine of a local board, empty for the shared board). */
export interface RoleStart { agentKey: string; projectId: string; writer: string; role: TeamRoleName; untilMs: number }

const starts = new Map<string, RoleStart>();
/** The most starts kept; the oldest goes first. */
const MAX_STARTS = 32;
const listeners = new Set<() => void>();
let version = 0;
const changed = () => { version++; listeners.forEach((l) => l()); };

/** Remembers that `agentKey` (`<node>/<agent>`) was started for `role` on this board. */
export function noteRoleStart(agentKey: string, board: { projectId: string; writer?: { id: string } }, role: TeamRoleName, now = Date.now()): void {
  if (!agentKey || !board.projectId) return;
  starts.delete(agentKey);
  starts.set(agentKey, { agentKey, projectId: board.projectId, writer: board.writer?.id ?? '', role, untilMs: now + ROLE_START_WAIT_MS });
  for (const [key, s] of starts) if (starts.size > MAX_STARTS || now >= s.untilMs) starts.delete(key);
  changed();
}

export function forgetRoleStart(agentKey: string): void {
  if (starts.delete(agentKey)) changed();
}

/** Forgets every start (tests, and a window that signs out). */
export function forgetRoleStarts(): void {
  if (starts.size > 0) { starts.clear(); changed(); }
}

/** Re-renders when a start is noted or forgotten. */
export function useRoleStarts(): number {
  return useSyncExternalStore((l) => { listeners.add(l); return () => { listeners.delete(l); }; }, () => version, () => version);
}

/** Where a started agent is: `starting` (not in the window's list yet), `waiting` (listed, but not running with a known run on a
 *  connected machine: its role cannot be given yet), or `ready` (the owner can give the role now). */
export type RoleStartState = 'starting' | 'waiting' | 'ready';

export interface RoleStartRow { start: RoleStart; state: RoleStartState; agent?: AgentTileModel; candidate?: TeamCandidate }

/**
 * The starts for this board still waiting for their role, oldest first. A start whose agent already holds a role on the team (`held`,
 * identities as JSON), whose wait is over, or whose agent was closed is left out. Pure: it reads the starts, never changes them.
 */
export function roleStartRows(board: { projectId: string; writer?: { id: string } }, agents: readonly AgentTileModel[], online: ReadonlySet<string>,
  held: ReadonlySet<string>, now = Date.now()): RoleStartRow[] {
  const writer = board.writer?.id ?? '';
  const rows: RoleStartRow[] = [];
  for (const start of [...starts.values()]) {
    if (!sameProject(start.projectId, board.projectId) || start.writer !== writer) continue;
    const agent = agents.find((a) => a.id === start.agentKey);
    const candidate = agent && candidateOf(agent);
    if (now >= start.untilMs || agent?.closed || (candidate && held.has(JSON.stringify(candidate.identity)))) continue;
    const ready = !!candidate && online.has(candidate.identity.node) && agent?.projectId !== undefined && sameProject(agent.projectId, board.projectId);
    rows.push({ start, state: !agent ? 'starting' : ready ? 'ready' : 'waiting', ...(agent ? { agent } : {}), ...(ready ? { candidate } : {}) });
  }
  return rows;
}
