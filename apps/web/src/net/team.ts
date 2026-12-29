// ADR-0155 slice 1, the window's side of a project's team: the roles the project's board writer assigned (`Snapshot.team`,
// `Event.team_changed`), kept per board as the board is (the hub for a shared board, a node for its own local board). A role describes an
// agent and grants nothing; the writer checks every change. Pure.
import { agora } from '../gen/agora.js';
import { foldProjectId } from '../terminal/typingGrant';

export const TEAM_CAPABILITY = 'team.v1';

export const TEAM_ROLES = ['leader', 'developer', 'reviewer', 'communications', 'board_keeper'] as const;
export type TeamRoleName = typeof TEAM_ROLES[number];

const ROLE_OF: Record<number, TeamRoleName> = {
  [agora.v1.TeamRole.TEAM_ROLE_LEADER]: 'leader',
  [agora.v1.TeamRole.TEAM_ROLE_DEVELOPER]: 'developer',
  [agora.v1.TeamRole.TEAM_ROLE_REVIEWER]: 'reviewer',
  [agora.v1.TeamRole.TEAM_ROLE_COMMUNICATIONS]: 'communications',
  [agora.v1.TeamRole.TEAM_ROLE_BOARD_KEEPER]: 'board_keeper',
};

export const WIRE_ROLE: Record<TeamRoleName, agora.v1.TeamRole> = {
  leader: agora.v1.TeamRole.TEAM_ROLE_LEADER,
  developer: agora.v1.TeamRole.TEAM_ROLE_DEVELOPER,
  reviewer: agora.v1.TeamRole.TEAM_ROLE_REVIEWER,
  communications: agora.v1.TeamRole.TEAM_ROLE_COMMUNICATIONS,
  board_keeper: agora.v1.TeamRole.TEAM_ROLE_BOARD_KEEPER,
};

/** The role a wire value names; `undefined` for unspecified or a value this window does not know. */
export const roleOf = (wire: number | null | undefined): TeamRoleName | undefined => ROLE_OF[wire ?? 0];

/** A run id is exactly 16 bytes; anything else is no run. Kept as lowercase hex so two ids compare by content. */
export function runHex(bytes: Uint8Array | null | undefined): string | undefined {
  if (!bytes || bytes.length !== 16) return undefined;
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

/** The bytes of `runHex`'s output (always 32 hex digits). */
export function runBytes(hex: string): Uint8Array {
  const out = new Uint8Array(hex.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  return out;
}

/** The node's durable record of an agent: the same node and agent id with another first run is another agent (ADR-0155 decision 1). */
export interface TeamIdentity { node: string; agent: string; firstRun: string }

export interface TeamMemberV { identity: TeamIdentity; role: TeamRoleName; boundRun?: string }

/**
 * One board's team. `writer` is the node of a local board, empty for the shared board. `version` is the uint64 team version as decimal
 * text: it goes back to the writer exactly (`expected_team_version`), and it can be above 2^53.
 */
/**
 * The owner's permission for the leader in force (ADR-0155 slice 2, `ProjectTeam.grant`): what the leader's bound run may do, until when.
 * Only the owner's windows get it; any other window holds a team without one.
 */
export interface TeamGrantV {
  leader: TeamIdentity; boundRun: string; actions: string[]; includeSkipPermissions: boolean; issuedAtMs: number; expiresAtMs: number;
  /** The device that signed it: a machine keeps the permission only while it trusts that device (t-2128 S7b). */
  signerDeviceId?: string;
}

export interface TeamV {
  projectId: string; writer: string; version: string; members: TeamMemberV[];
  /** The leader's permission in force at `version`, as the writer states it; absent when none (or not shown to this window). */
  grant?: TeamGrantV;
  /** A change came that was not the next version: this window missed one, so it does not know the members until the next snapshot. */
  stale?: boolean;
}

export const teamKey = (projectId: string, writer: string | undefined): string => JSON.stringify([foldProjectId(projectId), writer ?? '']);

/**
 * t-13635: whether `board` is a machine's own Review list that stays apart from the project's shared list for its roles: it has roles,
 * and the shared list writes a team (past version 0). The hub takes such a list in once its roles are cleared (ADR-0155, t-13635).
 */
export function ownListWaitsForRoles(board: { projectId: string; writer?: { id: string }; reviewEnabled?: boolean; teamOnly?: boolean }, teams: ReadonlyMap<string, TeamV> | undefined): boolean {
  if (!board.writer || !board.reviewEnabled || board.teamOnly) return false;
  const own = teams?.get(teamKey(board.projectId, board.writer.id));
  const shared = teams?.get(teamKey(board.projectId, undefined));
  return !!own && own.members.length > 0 && !!shared && shared.version !== '0';
}

/**
 * The board a Team tab and its changes address (t-2981): the writer `boards()` resolved for the hub's copy of a project (`teamWriter`),
 * else the board's own writer (none: the hub). Undefined when this copy shows no team (the window shows the writer's own board).
 */
export function teamBoard(board: { projectId: string; writer?: { id: string }; teamWriter?: string | null }): { projectId: string; writer?: { id: string } } | undefined {
  if (board.teamWriter === null) return undefined;
  const id = board.teamWriter ?? board.writer?.id;
  return id ? { projectId: board.projectId, writer: { id } } : { projectId: board.projectId };
}

const sameIdentity = (a: TeamIdentity, b: TeamIdentity) => a.node === b.node && a.agent === b.agent && a.firstRun === b.firstRun;

function identityOf(w: agora.v1.TeamAgentIdentity.$Properties | null | undefined): TeamIdentity | undefined {
  const firstRun = runHex(w?.firstRunId);
  if (!w?.nodeId || !w.agentId || !firstRun) return undefined;
  return { node: w.nodeId, agent: w.agentId, firstRun };
}

function memberOf(w: agora.v1.TeamMember.$Properties): TeamMemberV | undefined {
  const identity = identityOf(w.agent);
  const role = roleOf(w.role);
  if (!identity || !role) return undefined;
  const boundRun = runHex(w.boundRunId);
  return { identity, role, ...(boundRun ? { boundRun } : {}) };
}

function versionOf(x: { toString(): string } | number | null | undefined): bigint | undefined {
  if (x === null || x === undefined) return 0n;
  try {
    const v = BigInt(x.toString());
    return v >= 0n ? v : undefined;
  } catch {
    return undefined;
  }
}

const msOf = (x: { toString(): string } | number | null | undefined): number | undefined => {
  const v = x === null || x === undefined ? undefined : versionOf(x);
  return v === undefined || v > BigInt(Number.MAX_SAFE_INTEGER) ? undefined : Number(v);
};

/** The leader's permission as the writer states it; `undefined` when it names no leader, bound run, action or end. */
function grantOf(w: agora.v1.TeamGrant.$Properties | null | undefined): TeamGrantV | undefined {
  if (!w) return undefined;
  const leader = identityOf(w.leader);
  const boundRun = runHex(w.boundRunId);
  const issuedAtMs = msOf(w.issuedAtMs) ?? 0;
  const expiresAtMs = msOf(w.expiresAtMs);
  const actions = (w.actions ?? []).filter((a) => typeof a === 'string' && a !== '');
  if (!leader || !boundRun || !expiresAtMs || actions.length === 0) return undefined;
  const signer = w.signerDeviceId || undefined;
  return { leader, boundRun, actions, includeSkipPermissions: !!w.includeSkipPermissions, issuedAtMs, expiresAtMs, ...(signer ? { signerDeviceId: signer } : {}) };
}

/** A permission stays only while its leader is the team's leader: a leader change or removal ends it (the writer says so too). */
const keptGrant = (grant: TeamGrantV | undefined, members: readonly TeamMemberV[]): TeamGrantV | undefined =>
  grant && members.some((m) => m.role === 'leader' && sameIdentity(m.identity, grant.leader)) ? grant : undefined;

function addMember(members: TeamMemberV[], m: TeamMemberV): void {
  const i = members.findIndex((o) => sameIdentity(o.identity, m.identity));
  if (i >= 0) members[i] = m;
  else members.push(m);
}

/** A team as `Snapshot.team` (or a command's `CommandOk.team`) states it; `undefined` when it names no project or no readable version. */
export function teamOf(w: agora.v1.ProjectTeam.$Properties): TeamV | undefined {
  const version = versionOf(w.teamVersion);
  if (!w.projectId || version === undefined) return undefined;
  const members: TeamMemberV[] = [];
  for (const row of w.members ?? []) {
    const m = memberOf(row);
    if (m) addMember(members, m);
  }
  const grant = keptGrant(grantOf(w.grant), members);
  return { projectId: w.projectId, writer: w.localBoardNodeId ?? '', version: version.toString(), members, ...(grant ? { grant } : {}) };
}

/**
 * Keeps `next` unless the window holds the same board's team at a newer version (a late answer must not take a newer change back).
 * Returns whether it was kept.
 */
export function keepTeam(teams: Map<string, TeamV>, next: TeamV): boolean {
  const key = teamKey(next.projectId, next.writer);
  const held = teams.get(key);
  if (held && BigInt(held.version) > BigInt(next.version)) return false;
  teams.set(key, next);
  return true;
}

/**
 * Applies one `TeamChanged` from `producer`: all its updates and removals together, at its version. A change at or below the version
 * held is old and changes nothing. The writer moves the version by exactly one per change, so a change past the next version means this
 * window missed one: it keeps the version and marks the team stale instead of guessing its members. A change that would leave two
 * leaders is treated the same way (the hub drops it from its own copy). A node speaks only for its own local board; the hub for any
 * board it relays, and only the hub restates a whole team (`full`).
 */
export function applyTeamChanged(teams: Map<string, TeamV>, producer: string, w: agora.v1.TeamChanged.$Properties): boolean {
  const writer = w.localBoardNodeId ?? '';
  if (!w.projectId || (producer !== 'hub' && producer !== writer)) return false;
  const version = versionOf(w.teamVersion);
  if (version === undefined || version === 0n) return false;
  const key = teamKey(w.projectId, writer);
  const held = teams.get(key);
  const heldVersion = held ? BigInt(held.version) : 0n;
  // The hub's restatement (`full`, only to a window that set `Subscribe.team_restatements`): the whole team at its version replaces the
  // one held, even a stale one at that version. A node's own full statement is the hub's alone and never reaches a window.
  if (w.full) {
    if (producer !== 'hub' || version < heldVersion) return false;
    const members: TeamMemberV[] = [];
    for (const row of w.upserted ?? []) {
      const m = memberOf(row);
      if (m) addMember(members, m);
    }
    const single = members.filter((m) => m.role === 'leader').length <= 1;
    const grant = single ? keptGrant(grantOf(w.grant), members) : undefined;
    teams.set(key, { projectId: w.projectId, writer, version: version.toString(), members: single ? members : [], ...(single ? {} : { stale: true }),
      ...(grant ? { grant } : {}) });
    return true;
  }
  if (heldVersion >= version) return false;
  if (version !== heldVersion + 1n || held?.stale) {
    teams.set(key, { projectId: w.projectId, writer, version: version.toString(), members: [], stale: true });
    return true;
  }
  const removed = (w.removed ?? []).map(identityOf).filter((i): i is TeamIdentity => !!i);
  const members = (held?.members ?? []).filter((m) => !removed.some((r) => sameIdentity(r, m.identity)));
  for (const row of w.upserted ?? []) {
    const m = memberOf(row);
    if (m) addMember(members, m);
  }
  // The writer keeps the leader single; a change that would leave two is not applied piecemeal: the team waits, stale, for a whole one.
  if (members.filter((m) => m.role === 'leader').length > 1) {
    teams.set(key, { projectId: w.projectId, writer, version: version.toString(), members: [], stale: true });
    return true;
  }
  // The permission issued or renewed at this version replaces the one held; an end, or a change of leader, ends it.
  const grant = w.grantEnded ? undefined : keptGrant(w.grant ? grantOf(w.grant) : held?.grant, members);
  teams.set(key, { projectId: w.projectId, writer, version: version.toString(), members, ...(grant ? { grant } : {}) });
  return true;
}

/** The project's leader, if one is assigned (the writer keeps the role single). */
export const leaderOf = (team: TeamV | undefined): TeamMemberV | undefined => team?.members.find((m) => m.role === 'leader');

/**
 * t-6710 (ADR-0155, M8.10): whether the leader a card's history line names (`machine/agent`, as `leaderOfLine` reads it) is no longer the
 * team's leader, from the team this window holds: another agent leads now, or the team has no leader. Nothing is said (false) when the
 * window holds no team for the board, or one that missed a change (`stale`: it does not know the members until the next snapshot).
 * The line is only a comparison with the team now; the hub keeps no record of who led when.
 */
export function isFormerLeader(team: TeamV | undefined, leader: string): boolean {
  if (!team || team.stale) return false;
  const now = leaderOf(team);
  return !now || `${now.identity.node}/${now.identity.agent}` !== leader;
}

/**
 * The member an agent is, matched on the whole identity when the window knows the agent's first run (the owner's window). Without it,
 * only a live run the writer bound to a member says which member it is: an agent id alone never carries a role.
 */
export function memberFor(team: TeamV | undefined, agent: { node: string; agent: string; firstRun?: string; run?: string }): TeamMemberV | undefined {
  if (!team) return undefined;
  if (agent.firstRun) return team.members.find((m) => sameIdentity(m.identity, { node: agent.node, agent: agent.agent, firstRun: agent.firstRun! }));
  if (!agent.run) return undefined;
  return team.members.find((m) => m.boundRun === agent.run && m.identity.node === agent.node && m.identity.agent === agent.agent);
}

/**
 * How a member stands, for the Team view: `live` the writer bound the agent's current run; `not-running` the role is kept with no live
 * run (ended, restarted, or never bound); `offline` its machine is not connected; `unseen` this window does not show the agent.
 */
export type TeamMemberState = 'live' | 'not-running' | 'offline' | 'unseen';

export interface TeamAgentLike { id: string; machineId?: string; runId?: Uint8Array; closed?: boolean; firstRunId?: string }

export interface TeamRow<A extends TeamAgentLike> { member: TeamMemberV; agent?: A; state: TeamMemberState }

const ROLE_ORDER: Record<TeamRoleName, number> = { leader: 0, developer: 1, reviewer: 2, communications: 3, board_keeper: 4 };

/**
 * ADR-0155 point 10, the Board's role badges: each agent tile id (`<node>/<agent>`) the team gives a role to, as `teamRows` matches it
 * (its first run, or the run the writer bound when this window has no first runs). An agent of the same id with another first run has none.
 */
export function rolesByAgent(team: TeamV | undefined, agents: readonly TeamAgentLike[]): Map<string, TeamRoleName> {
  const roles = new Map<string, TeamRoleName>();
  if (team?.stale) return roles;
  for (const row of teamRows(team, agents, new Set())) if (row.agent) roles.set(row.agent.id, row.member.role);
  return roles;
}

/** t-5806: an agent's role where it is named, and why its run is not the one at work when it is not (`RoleBadge`'s `away`). */
export interface AgentRoleV { role: TeamRoleName; away?: 'not-running' | 'restarted' | 'offline' }

/**
 * t-5806: every shown agent's team role across the window's teams, by agent tile id (`<node>/<agent>`), as `teamRows` matches it: its first
 * run, or the run the writer bound when this window has no first runs. A member whose agent is not the bound run is `away` (`offline`
 * when its machine is not connected). A team this window missed a change of (`stale`) names no one.
 */
export function agentRoles(teams: Iterable<TeamV> | undefined, agents: readonly TeamAgentLike[], online: ReadonlySet<string>): Map<string, AgentRoleV> {
  const roles = new Map<string, AgentRoleV>();
  for (const team of teams ?? []) {
    if (team.stale) continue;
    for (const row of teamRows(team, agents, online)) {
      if (!row.agent) continue;
      roles.set(row.agent.id, { role: row.member.role, ...(row.state === 'live' ? {} : { away: row.state === 'offline' ? 'offline' : runsAgain(row) ? 'restarted' : 'not-running' }) });
    }
  }
  return roles;
}

/**
 * t-9208: a member whose agent runs again under a run the role is not given to yet (ADR-0155 point 1: a new run has no binding until the
 * owner gives it the role): it is running, so it is "restarted", not "not running"; the Team tab offers the role to that run.
 * t-17060: the board's writer takes the binding away when the earlier run ends, so a member without a bound run runs again just the same.
 */
export function runsAgain(row: TeamRow<TeamAgentLike>): boolean {
  return row.state === 'not-running' && !!row.agent && !row.agent.closed && !!row.agent.runId?.length;
}

/** The team's rows, leader first, then by role; each with the agent this window shows for it, if any. */
export function teamRows<A extends TeamAgentLike>(team: TeamV | undefined, agents: readonly A[], online: ReadonlySet<string>): TeamRow<A>[] {
  if (!team) return [];
  const rows = team.members.map((member): TeamRow<A> => {
    const { node, agent: local } = member.identity;
    const agent = agents.find((a) => {
      if (a.id !== `${node}/${local}`) return false;
      const run = a.closed ? undefined : runHex(a.runId);
      return memberFor({ ...team, members: [member] }, { node, agent: local, ...(a.firstRunId ? { firstRun: a.firstRunId } : {}), ...(run ? { run } : {}) }) === member;
    });
    const live = !!agent && !agent.closed && !!member.boundRun && runHex(agent.runId) === member.boundRun;
    const state: TeamMemberState = !online.has(node) ? 'offline' : live ? 'live' : agent ? 'not-running' : 'unseen';
    return { member, ...(agent ? { agent } : {}), state };
  });
  return rows.sort((a, b) => ROLE_ORDER[a.member.role] - ROLE_ORDER[b.member.role]);
}

/**
 * t-11062: the team's leader first, the others in the order given; a list with no leader comes back as it is. Home's state groups and the
 * Agents list's groups put the leader on top this way (a leader that is away keeps its place: its run is not the one at work).
 */
export function leaderFirst<T extends { id: string }>(list: readonly T[], roles: ReadonlyMap<string, AgentRoleV>): T[] {
  const i = list.findIndex((a) => { const r = roles.get(a.id); return r?.role === 'leader' && !r.away; });
  return i <= 0 ? [...list] : [list[i]!, ...list.slice(0, i), ...list.slice(i + 1)];
}
