// ADR-0155 slice 1, the owner's changes to a project's team from the window: choose the leader, give or change a role, take a role away,
// and give a role to the agent's current run. Each is one command to the board's writer (the hub for a shared board, the node of a local
// board) at the exact team version the window holds; the writer checks it and answers with the team or a refusal. Pure.
import { agora } from '../gen/agora.js';
import type { AgentTileModel } from '../model';
import { foldProjectId, sameProject } from '../terminal/typingGrant';
import type { CommandBody } from './live';
import { t } from '../i18n';
import { mayHaveHappened, refusalSentence, refusalWhat, retryHelps, type Outcome } from './errorText';
import { boardFullKey, refusalKey } from './refusal';
import { answerLost } from './requestKey';
import { runBytes, runHex, WIRE_ROLE, type TeamIdentity, type TeamRoleName, type TeamV } from './team';

/** An agent the owner can give a role to now: running, on a connected machine, in the project, and its first run known. */
export interface TeamCandidate { agent: AgentTileModel; identity: TeamIdentity; run: string }

export type IneligibleReason =
  | { key: 'team-reason-other-project'; project: string }
  | { key: 'team-reason-other-machine'; machine: string }
  | { key: 'team-reason-offline' }
  | { key: 'team-reason-ended' }
  | { key: 'team-reason-no-first-run' }
  | { key: 'team-reason-terminal' };

export interface IneligibleCandidate { agent: AgentTileModel; reason: IneligibleReason }

export function candidateOf(agent: AgentTileModel): TeamCandidate | undefined {
  const node = agent.machineId;
  const run = agent.closed ? undefined : runHex(agent.runId);
  const slash = agent.id.indexOf('/');
  if (!node || !run || !agent.firstRunId || slash <= 0 || agent.id.slice(0, slash) !== node) return undefined;
  return { agent, identity: { node, agent: agent.id.slice(slash + 1), firstRun: agent.firstRunId }, run };
}

function lookupProjectName(projectNames: ReadonlyMap<string, string> | undefined, projectId: string): string | undefined {
  if (!projectNames) return undefined;
  const direct = projectNames.get(projectId) ?? projectNames.get(foldProjectId(projectId));
  if (direct !== undefined) return direct;
  for (const [id, name] of projectNames) if (sameProject(id, projectId)) return name;
  return undefined;
}

/** Why an agent cannot be chosen for this board's team, or undefined when eligible. */
export function ineligibleReason(
  agent: AgentTileModel,
  board: { projectId: string; writer?: { id: string } },
  online: ReadonlySet<string>,
  projectNames?: ReadonlyMap<string, string>,
): IneligibleReason | undefined {
  if (agent.closed) return { key: 'team-reason-ended' };
  if (!agent.kind || agent.kind === 'shell') return { key: 'team-reason-terminal' };
  if (!agent.machineId || !online.has(agent.machineId)) return { key: 'team-reason-offline' };
  if (!agent.projectId || !sameProject(agent.projectId, board.projectId)) {
    const project = agent.project || (agent.projectId ? lookupProjectName(projectNames, agent.projectId) : undefined) || agent.projectId || '—';
    return { key: 'team-reason-other-project', project };
  }
  if (board.writer && agent.machineId !== board.writer.id) {
    return { key: 'team-reason-other-machine', machine: agent.machine || agent.machineId };
  }
  if (!candidateOf(agent)) return { key: 'team-reason-no-first-run' };
  return undefined;
}

/**
 * The agents the owner may choose from for this board: running agents of the project on a connected machine, with a known first run
 * (only the owner's window has it); for a local board only the agents on that board's machine. Plain terminals are left out.
 */
export function teamCandidates(agents: readonly AgentTileModel[], board: { projectId: string; writer?: { id: string } }, online: ReadonlySet<string>): TeamCandidate[] {
  return agents.flatMap((a) => {
    if (!a.projectId || !sameProject(a.projectId, board.projectId) || !a.kind || a.kind === 'shell' || (board.writer && a.machineId !== board.writer.id)) return [];
    const c = candidateOf(a);
    return c && online.has(c.identity.node) ? [c] : [];
  });
}

/** Agents that cannot take a role in this board's team, each with its one-line reason. */
export function teamIneligible(
  agents: readonly AgentTileModel[],
  board: { projectId: string; writer?: { id: string } },
  online: ReadonlySet<string>,
  projectNames?: ReadonlyMap<string, string>,
): IneligibleCandidate[] {
  return agents.flatMap((agent) => {
    const reason = ineligibleReason(agent, board, online, projectNames);
    return reason ? [{ agent, reason }] : [];
  });
}

export type TeamChange =
  /**
   * Give `role` to the agent, tied to its current run `run` when it has one (`leader` needs it, and moves the single leader role to it);
   * a role given without a run is kept with no live run.
   */
  | { kind: 'role'; role: TeamRoleName; identity: TeamIdentity; run?: string }
  /** Take the member's role away. */
  | { kind: 'clear'; identity: TeamIdentity }
  /** Keep the member's role but no longer tie it to the run it is tied to. */
  | { kind: 'unbind'; identity: TeamIdentity; boundRun: string };

type Uint64 = NonNullable<agora.v1.TeamRoleSet.$Properties['expectedTeamVersion']>;

/** A uint64 for the encoder as its low and high words, exact above 2^53 whether or not the page has a Long class (`LongBits.from`). */
export function uint64(decimal: string): Uint64 {
  const v = BigInt(decimal);
  return { low: Number(v & 0xffffffffn) | 0, high: Number((v >> 32n) & 0xffffffffn) | 0, unsigned: true } as unknown as Uint64;
}

const wireIdentity = (i: TeamIdentity): agora.v1.TeamAgentIdentity.$Properties => ({ nodeId: i.node, agentId: i.agent, firstRunId: runBytes(i.firstRun) });

/**
 * The command for a change, addressed to the board's writer (`''` is the hub). The version is the team's as the window holds it, as
 * decimal text, so a version above 2^53 reaches the writer exactly; zero before the first change.
 */
export function teamRequest(board: { projectId: string; writer?: { id: string } }, team: TeamV | undefined, change: TeamChange): { node: string; body: CommandBody } {
  const node = board.writer?.id ?? '';
  const common = { projectId: board.projectId, expectedTeamVersion: uint64(team?.version ?? '0'), agent: wireIdentity(change.identity) };
  if (change.kind === 'unbind') return { node, body: { teamUnbind: { ...common, expectedBoundRunId: runBytes(change.boundRun) } } };
  if (change.kind === 'clear') return { node, body: { teamRoleSet: { ...common, clear: true } } };
  return { node, body: { teamRoleSet: { ...common, ...(change.run ? { expectedRunId: runBytes(change.run) } : {}), role: WIRE_ROLE[change.role] } } };
}

/** The locale key for a refused team change. A stale version means someone changed the team first: the owner looks again. */
export function teamRefusal(error: unknown): string {
  const { code, params } = (error ?? {}) as { code?: string; params?: Record<string, string> };
  // F518996: the link is away (nothing was sent), or it ended before the answer (it may be done; nothing sends it again by itself).
  if (code === 'link.away') return 'link-offline';
  if (answerLost((error ?? {}) as { code?: string })) return 'team-answer-lost';
  // The spec words it `team_version`; the message's own field is `expected_team_version` (team.proto): either is a changed team.
  if (code === 'protocol.invalid_message' && (params?.field === 'team_version' || params?.field === 'expected_team_version')) return 'team-refused-changed';
  if (code === 'protocol.invalid_message' && (params?.field === 'expected_run_id' || params?.field === 'expected_bound_run_id')) return 'team-refused-run';
  // `agent`: not running in this project; `node_id`/`agent_id`/`first_run_id`: its node never vouched for that identity.
  if (code === 'protocol.invalid_message' && params?.field === 'agent') return 'team-refused-agent-not-in-project';
  if (code === 'protocol.invalid_message' && ['node_id', 'agent_id', 'first_run_id'].includes(params?.field ?? '')) return 'team-refused-agent';
  if (code === 'protocol.invalid_message' && params?.field === 'change') return 'team-refused-unchanged';
  if (code === 'team.joining') return 'team-refused-joining';
  // `project_id`: the machine does not keep this project's team: the project is not one of its, or its board became the hub's to
  // write (shared) meanwhile (t-2982). Which of the two the code does not say (t-6016).
  if (code === 'protocol.invalid_message' && params?.field === 'project_id') return 'team-refused-project';
  if (code === 'auth.forbidden') return 'team-refused-forbidden';
  if (code === 'node.offline') return 'team-refused-offline';
  if (code === 'board.full') return boardFullKey(params);
  return (code && refusalKey(code)) || 'team-refused';
}

/** A refused team change as the window keeps it until it is drawn: a locale key, or a refusal beside its key, so a code the window has
 *  no words of its own for is said in the shared error words with its parameters (t-11993, after t-11979). */
export type TeamError = string | { key: string; refusal: unknown };
export const teamRefused = (error: unknown): TeamError => ({ key: teamRefusal(error), refusal: error });
export const TEAM_OUTCOME: Outcome = { general: 'team-refused', notDone: 'team-not-changed', uncertain: 'team-uncertain' };
/** Whether the change may have been made after all (t-13602): the link ended, or no answer came in time. */
export const teamMaybe = (e: TeamError): boolean => typeof e !== 'string' && (e.key === 'team-answer-lost' || mayHaveHappened(e.refusal));
/** The shared error words for it, when the window has only its general failure ("The change did not go through"): what happened, under
 *  the title that says the team was not changed. None when it may have been changed. */
export function teamShared(e: TeamError): string | undefined {
  if (typeof e === 'string' || e.key !== 'team-refused' || teamMaybe(e)) return undefined;
  const what = refusalWhat(e.refusal)?.what;
  return what && retryHelps(e.refusal) ? `${what} ${t('refused-try-again')}` : what;
}
export const teamWords = (e: TeamError): string =>
  // F518996's own words for a lost answer stay; any other refusal that may have come after the change says so in the shared way.
  (teamMaybe(e) && (e as { key: string }).key !== 'team-answer-lost' ? refusalSentence((e as { refusal: unknown }).refusal, TEAM_OUTCOME) : teamShared(e) ?? t(typeof e === 'string' ? e : e.key));
/** The title over a refused change: "not changed", or "may have changed" when the machine may have made it. */
export const teamTitle = (e: TeamError): string => t(teamMaybe(e) ? 'team-maybe-title' : 'team-refused-title');
