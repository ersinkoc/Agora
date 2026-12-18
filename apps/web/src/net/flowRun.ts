// t-6005 S5b (ADR-0169 decision 7): a card's place in its flow, read from `TaskSnapshot.flow_run`. Absent, or of a state this window
// does not know, it is no run at all: the card shows nothing rather than guess. And a board's flow as its writer last changed it
// (`FlowChanged`), kept by the view since this window opened.
import { agora } from '../gen/agora.js';
import type { FlowBinding, TaskFlowRun } from '../flows/flow';
import type { FlowState } from '../flows/flowSource';
import { FLOW_BUDGET_DEFAULT, type SpecialistPin } from './flowEnable';
import { teamKey, type TeamRoleName } from './team';
import { foldProjectId } from '../terminal/typingGrant';

const STATES: Record<number, TaskFlowRun['state']> = {
  [agora.v1.TaskFlowRunState.TASK_FLOW_RUN_STATE_RUNNING]: 'running',
  [agora.v1.TaskFlowRunState.TASK_FLOW_RUN_STATE_WAITING]: 'waiting',
  [agora.v1.TaskFlowRunState.TASK_FLOW_RUN_STATE_PAUSED]: 'paused',
  [agora.v1.TaskFlowRunState.TASK_FLOW_RUN_STATE_ENDED]: 'ended',
};
const hex = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');

export function flowRunOf(r: agora.v1.TaskFlowRun.$Properties | null | undefined): TaskFlowRun | undefined {
  const state = r?.state != null ? STATES[r.state] : undefined;
  if (!r || !state || !r.name || !r.stepId || r.flowSha256?.length !== 32) return undefined;
  return { name: r.name, sha: hex(r.flowSha256), stepId: r.stepId, loopCount: r.loopCount ?? 0, ...(r.lastNote ? { lastNote: r.lastNote } : {}), state };
}

/** A flow's last change as the window saw it. `statement` only in the owner's windows. */
export interface FlowChangedV {
  projectId: string;
  /** The board's writer: a machine's id, empty for the hub. */
  writer: string;
  name: string;
  sha: string;
  state: FlowState;
  teamVersion: string;
  atMs: number;
  /** ADR-0176: its writer's count, kept only for this flow while it is in force (`applyFlowUse`). */
  use?: { tasks: number; checksThisHour: number };
  pins?: SpecialistPin[];
  statement?: {
    text: Uint8Array;
    bindings: FlowBinding[];
    limits: { tasks: number; stepsPerTask: number; checksPerHour: number };
    includeSkipPermissions: boolean;
    issuedAtMs: number;
    expiresAtMs: number;
    signerDeviceId: string;
  };
}

const STATE: Record<number, FlowState> = {
  [agora.v1.FlowState.FLOW_STATE_ENABLED]: 'enabled',
  [agora.v1.FlowState.FLOW_STATE_STOPPED]: 'stopped',
  [agora.v1.FlowState.FLOW_STATE_BUDGET_SPENT]: 'budget_spent',
  [agora.v1.FlowState.FLOW_STATE_EXPIRED]: 'expired',
  [agora.v1.FlowState.FLOW_STATE_REPLACED]: 'replaced',
};
const ROLE: Record<number, TeamRoleName> = {
  [agora.v1.TeamRole.TEAM_ROLE_LEADER]: 'leader',
  [agora.v1.TeamRole.TEAM_ROLE_DEVELOPER]: 'developer',
  [agora.v1.TeamRole.TEAM_ROLE_REVIEWER]: 'reviewer',
  [agora.v1.TeamRole.TEAM_ROLE_COMMUNICATIONS]: 'communications',
  [agora.v1.TeamRole.TEAM_ROLE_BOARD_KEEPER]: 'board_keeper',
};
const num = (v: number | { toString(): string } | null | undefined): number => (v == null ? 0 : Number(v.toString()));
const big = (v: number | { toString(): string } | null | undefined): bigint | undefined => {
  try { return v == null ? undefined : BigInt(v.toString()); } catch { return undefined; }
};
/** The key a writer's flow is kept under: as `flowKey` resolves a board (the project, with its machine for a machine's own board). */
const keyOf = (projectId: string, writer: string): string => (writer ? teamKey(projectId, writer) : foldProjectId(projectId));

function statementOf(s: agora.v1.FlowStatement.$Properties | null | undefined): FlowChangedV['statement'] {
  if (!s?.flow?.length) return undefined;
  const bindings: FlowBinding[] = [];
  for (const b of s.bindings ?? []) {
    if (!b.slot) continue;
    const role = b.role != null ? ROLE[b.role] : undefined;
    if (role) bindings.push({ slot: b.slot, role });
    else if (b.agent?.nodeId && b.agent.agentId) {
      bindings.push({ slot: b.slot, agent: { node: b.agent.nodeId, agent: b.agent.agentId, name: b.agent.agentId, firstRun: hex(b.agent.firstRunId ?? new Uint8Array()) } });
    }
  }
  const zero = (v: number | null | undefined, d: number) => (v ? v : d);
  return {
    text: s.flow, bindings,
    limits: { tasks: zero(s.budget?.tasks, FLOW_BUDGET_DEFAULT.tasks), stepsPerTask: zero(s.budget?.stepsPerTask, FLOW_BUDGET_DEFAULT.stepsPerTask),
      checksPerHour: zero(s.budget?.checksPerHour, FLOW_BUDGET_DEFAULT.checksPerHour) },
    includeSkipPermissions: !!s.includeSkipPermissions, issuedAtMs: num(s.issuedAtMs), expiresAtMs: num(s.expiresAtMs),
    signerDeviceId: s.signerDeviceId ?? '',
  };
}

/**
 * Keeps a writer's `FlowChanged`: from the hub for the shared board, from the machine itself for its own board. A change at an older
 * team version than the one held is late and kept out; `REPLACED` of another version leaves the one that replaced it.
 */
export function applyFlowChanged(flows: Map<string, FlowChangedV>, producer: string, c: agora.v1.FlowChanged.$Properties, atMs: number): boolean {
  const state = c.state != null ? STATE[c.state] : undefined;
  const version = big(c.teamVersion);
  if (!c.projectId || !state || version === undefined || c.flowSha256?.length !== 32) return false;
  const writer = producer === 'hub' ? '' : producer;
  const key = keyOf(c.projectId, writer);
  const held = flows.get(key);
  const sha = hex(c.flowSha256);
  if (held && BigInt(held.teamVersion) > version) return false;
  if (held && state === 'replaced' && held.sha !== sha) return false;
  const statement = statementOf(c.statement);
  // The same text can be installed again with different assignments. A budget pause alone can inherit its pins.
  const pins = statement && c.specialistPins?.length ? c.specialistPins.map(p => ({
    slot: p.slot ?? '', id: String(p.role?.id ?? 0), revision: String(p.role?.revision ?? 0), run: hex(p.runId ?? new Uint8Array()),
  })) : state === 'budget_spent' && held?.sha === sha && held.teamVersion === version.toString() ? held.pins : undefined;
  flows.set(key, { ...(pins ? { pins } : {}), projectId: c.projectId, writer, name: c.name ?? '', sha, state, teamVersion: version.toString(), atMs,
    // A stop or end of the same flow keeps what its enable said.
    ...(statement ? { statement } : held?.sha === sha && held.statement ? { statement: held.statement } : {}),
    // ADR-0176: an enable gives a fresh budget, its count unknown until told; a pause of the same flow (still in force) keeps it, and
    // its end drops it.
    ...(state === 'budget_spent' && held?.sha === sha && held.use ? { use: held.use } : {}) });
  return true;
}

/** ADR-0176 (agent-224): a writer's count of its flow's use, applied only under the flow this window holds in force for that board,
 * named by the same hash: a count for no flow, another version or an ended one is dropped. */
export function applyFlowUse(flows: Map<string, FlowChangedV>, producer: string, c: agora.v1.FlowUseChanged.$Properties): boolean {
  if (!c.projectId || c.flowSha256?.length !== 32 || !c.use) return false;
  const key = keyOf(c.projectId, producer === 'hub' ? '' : producer);
  const held = flows.get(key);
  if (!held || held.sha !== hex(c.flowSha256) || (held.state !== 'enabled' && held.state !== 'budget_spent')) return false;
  flows.set(key, { ...held, use: { tasks: c.use.tasksTaken ?? 0, checksThisHour: c.use.checksThisHour ?? 0 } });
  return true;
}
