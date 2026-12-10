// t-5807: the Map's Team tab, a project's hierarchy as a graph: the owner (a person), the leader, one column per role with its members,
// and the project's agents the team gives no role in a "No role" column. Pure: the same input gives the same graph, in a fixed order, so
// the picture never moves by itself; the render reads it and never changes it.
import { machineKey, type AgentTileModel } from '../model';
import { foldProjectId } from '../terminal/typingGrant';
import { TEAM_ROLES, teamRows, type TeamMemberState, type TeamMemberV, type TeamRoleName, type TeamV } from './team';
import type { BoardModel } from './view';

/** The roles a column is drawn for, in the team's order, and the column of agents with none. */
export type TeamColumnRole = Exclude<TeamRoleName, 'leader'> | 'none';
export const TEAM_COLUMNS: readonly TeamColumnRole[] = [...TEAM_ROLES.filter((r): r is Exclude<TeamRoleName, 'leader'> => r !== 'leader'), 'none'];

export interface TeamNode {
  /** `<node>/<agent>`: the agent's id, or the member's identity when this window shows no agent for it. */
  id: string;
  agent?: AgentTileModel;
  member?: TeamMemberV;
  /** The member's state as the Team tab of the board says it; a no-role agent has none. */
  state?: TeamMemberState;
  /** Its process runs now (it is not closed). A node that does not run is drawn dimmed, never hidden. */
  running: boolean;
  /** Its role is bound to the run that is live now. */
  bound: boolean;
  /** The board card it holds now (claimed by it). */
  task?: { id: string; taskId?: string; title: string };
  /** The paths it holds leases on, sorted. */
  leases: readonly string[];
}

export interface TeamColumn { role: TeamColumnRole; nodes: TeamNode[] }

export interface TeamGraph {
  leader?: TeamNode;
  /** Only the columns with members, in TEAM_COLUMNS order. */
  columns: TeamColumn[];
  /** The team was missed a change: who is in it is not known until the next snapshot. */
  stale: boolean;
  /** Nothing to draw: no member and no agent of the project (after the filters). */
  empty: boolean;
}

export interface TeamGraphInput {
  projectId: string;
  team?: TeamV;
  agents: readonly AgentTileModel[];
  board?: Pick<BoardModel, 'tasks' | 'leases'>;
  /** The machines online now: a member on another machine reads as offline. */
  online: ReadonlySet<string>;
  /** Only the agents on this machine (its id). The leader is always drawn, so the members keep their head. */
  machine?: string;
  /** Only the agents that run now. */
  runningOnly?: boolean;
}

const nameOf = (n: TeamNode) => (n.agent?.name ?? n.member?.identity.agent ?? n.id).toLocaleLowerCase('en');
const byName = (a: TeamNode, b: TeamNode) => nameOf(a) < nameOf(b) ? -1 : nameOf(a) > nameOf(b) ? 1 : a.id < b.id ? -1 : a.id > b.id ? 1 : 0;

export function teamGraph({ projectId, team, agents, board, online, machine, runningOnly }: TeamGraphInput): TeamGraph {
  const project = foldProjectId(projectId);
  const ofProject = agents.filter((a) => a.projectId !== undefined && foldProjectId(a.projectId) === project);
  const tasks = new Map<string, TeamNode['task']>();
  for (const task of board?.tasks ?? []) {
    if (task.status !== 'claimed' || !task.ownerId || tasks.has(task.ownerId)) continue;
    tasks.set(task.ownerId, { id: task.id, ...(task.taskId ? { taskId: task.taskId } : {}), title: task.title });
  }
  const leases = new Map<string, string[]>();
  for (const lease of board?.leases ?? []) {
    if (!lease.holderId) continue;
    const held = leases.get(lease.holderId) ?? [];
    held.push(lease.path);
    leases.set(lease.holderId, held);
  }
  const node = (id: string, agent: AgentTileModel | undefined, member?: TeamMemberV, state?: TeamMemberState): TeamNode => {
    const task = agent ? tasks.get(agent.id) : undefined;
    return {
      id, ...(agent ? { agent } : {}), ...(member ? { member } : {}), ...(state ? { state } : {}),
      running: !!agent && !agent.closed, bound: state === 'live',
      ...(task ? { task } : {}),
      leases: agent ? [...(leases.get(agent.id) ?? [])].sort() : [],
    };
  };
  const stale = !!team?.stale;
  // A member is matched among every agent the window shows (by id and run), as the board's Team tab matches it.
  const rows = stale ? [] : teamRows(team, agents, online);
  const seen = new Set<string>();
  let leader: TeamNode | undefined;
  const columns = new Map<TeamColumnRole, TeamNode[]>();
  const keep = (n: TeamNode) => {
    const on = n.agent ? machineKey(n.agent) : n.member?.identity.node;
    if (machine !== undefined && on !== machine) return false;
    return !runningOnly || n.running;
  };
  for (const row of rows) {
    const id = row.agent?.id ?? `${row.member.identity.node}/${row.member.identity.agent}`;
    if (row.agent) seen.add(row.agent.id);
    const n = node(id, row.agent, row.member, row.state);
    if (row.member.role === 'leader') { leader ??= n; continue; }
    if (!keep(n)) continue;
    const role = row.member.role;
    columns.set(role, [...(columns.get(role) ?? []), n]);
  }
  for (const agent of ofProject) {
    if (seen.has(agent.id)) continue;
    const n = node(agent.id, agent);
    if (keep(n)) columns.set('none', [...(columns.get('none') ?? []), n]);
  }
  const out: TeamColumn[] = TEAM_COLUMNS.flatMap((role) => {
    const nodes = columns.get(role);
    return nodes?.length ? [{ role, nodes: [...nodes].sort(byName) }] : [];
  });
  return { ...(leader ? { leader } : {}), columns: out, stale, empty: !leader && out.length === 0 };
}
