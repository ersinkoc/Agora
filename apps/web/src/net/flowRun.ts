// t-6005 S5b (ADR-0169 decision 7): a card's place in its flow, read from `TaskSnapshot.flow_run`. Absent, or of a state this window
// does not know, it is no run at all: the card shows nothing rather than guess. And a board's flow as its writer last changed it
// (`FlowChanged`), kept by the view since this window opened.
import { agora } from '../gen/agora.js';
import { pauseReason } from '../flows/flowPause';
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
  const pausedWhy = state === 'paused' ? pauseReason(r.pausedWhy) : undefined;
  return { name: r.name, sha: hex(r.flowSha256), stepId: r.stepId, loopCount: r.loopCount ?? 0,
    ...(r.lastNote ? { lastNote: r.lastNote } : {}), ...(r.note ? { note: r.note } : {}), ...(r.checkOutput ? { checkOutput: r.checkOutput } : {}), state, ...(pausedWhy ? { pausedWhy } : {}) };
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
  /** Highest team version seen before promotion. The promoted flow keeps its own earlier version. */
  seenVersion?: string;
  /** ADR-0176: its writer's count, kept only for this flow while it is in force (`applyFlowUse`). */
  use?: { tasks: number; checksThisHour: number };
  /** Last total this window saw before Stop. Hourly checks are no longer current. */
  stoppedTasks?: number;
  pins?: SpecialistPin[];
  /** ADR-0169 Amendment D (t-11088 c1): the board's other flows in force beside this one, the flow enabled last, in the order enabled.
   *  Kept on the last one only, as the hub keeps them (`flows_beside`): when it ends, the newest of them takes its place. */
  beside?: readonly FlowChangedV[];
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

/** A writer keeps at most eight flows in force on a board (ADR-0169 Amendment D): the last one and seven beside it. */
const MAX_BESIDE = 7;
const inForce = (f: FlowChangedV): boolean => f.state === 'enabled' || f.state === 'budget_spent';
const withBeside = (f: FlowChangedV, beside: readonly FlowChangedV[]): FlowChangedV => {
  const { beside: _, ...rest } = f;
  return beside.length ? { ...rest, beside } : rest;
};

/**
 * Keeps a writer's `FlowChanged`: from the hub for the shared board, from the machine itself for its own board. A change at an older
 * team version than the one held is late and kept out; `REPLACED` of another version leaves the one that replaced it.
 *
 * ADR-0169 Amendment D (t-11088 c1), as the hub's view keeps them: another flow enabled while the last is in force goes beside it; the
 * last one's end brings the newest beside in its place; a change of a flow beside moves that one only, against its own version.
 */
export function applyFlowChanged(flows: Map<string, FlowChangedV>, producer: string, c: agora.v1.FlowChanged.$Properties, atMs: number): boolean {
  const state = c.state != null ? STATE[c.state] : undefined;
  const version = big(c.teamVersion);
  if (!c.projectId || !state || version === undefined || c.flowSha256?.length !== 32) return false;
  const writer = producer === 'hub' ? '' : producer;
  const key = keyOf(c.projectId, writer);
  const last = flows.get(key);
  const sha = hex(c.flowSha256);
  const beside = last?.beside ?? [];
  const at = beside.findIndex((f) => f.sha === sha);
  // Enables advance the board's team version. A stop or pause still names the original enable,
  // even after a newer neighbor ended. At the same version only forward state changes are new.
  const current = last?.sha === sha ? last : beside[at];
  const seen = last?.seenVersion ?? last?.teamVersion;
  // REPLACED can share the successor's version, in either delivery order.
  const successor = last?.state === 'replaced' && last.sha !== sha && state === 'enabled' && version === BigInt(last.teamVersion);
  if (last && !current && inForce(last) && state !== 'enabled' && state !== 'budget_spent') return false;
  if (!successor && seen !== undefined && version <= BigInt(seen)) {
    if (!current || version < BigInt(current.teamVersion) || state === 'enabled') return false;
    if (version === BigInt(current.teamVersion) && state === current.state) return false;
    if (state === 'budget_spent' && !inForce(current)) return false;
  }
  if (last && at >= 0 && last.sha !== sha) {
    const kept = beside[at]!;
    const others = beside.filter((_, i) => i !== at);
    if (state === 'enabled') {
      // The same flow enabled again: it becomes the last, and the one that was the last goes beside it while in force.
      const moved = changed(kept, c, state, version, sha, writer, atMs);
      flows.set(key, withBeside(moved, [...others, ...(inForce(last) ? [withBeside(last, [])] : [])].slice(-MAX_BESIDE)));
    } else if (state === 'budget_spent') {
      flows.set(key, withBeside(last, beside.map((f, i) => (i === at ? changed(kept, c, state, version, sha, writer, atMs) : f))));
    } else {
      flows.set(key, withBeside(last, others));
    }
    return true;
  }
  const held = last;
  if (held && state === 'replaced' && held.sha !== sha) return false;
  if (held && held.sha !== sha && (state === 'enabled' || state === 'budget_spent')) {
    // Another flow: the last one, while in force, goes beside the new one (a replacement tells it replaced, before or after). A
    // snapshot lists a board's flows in the order enabled, one paused at its budget among them.
    const next = changed(undefined, c, state, version, sha, writer, atMs);
    flows.set(key, withBeside(next, [...beside, ...(inForce(held) ? [withBeside(held, [])] : [])].slice(-MAX_BESIDE)));
    return true;
  }
  if (held && held.sha === sha && state !== 'enabled' && state !== 'budget_spent' && beside.length) {
    // The last one ended: the newest beside takes its place.
    flows.set(key, withBeside({ ...beside[beside.length - 1]!, seenVersion: seen ?? held.teamVersion }, beside.slice(0, -1)));
    return true;
  }
  const next = changed(held?.sha === sha ? held : undefined, c, state, version, sha, writer, atMs);
  if (seen && BigInt(seen) > version) next.seenVersion = seen;
  flows.set(key, withBeside(next, beside));
  return true;
}

/** A flow's record after its writer's change `c`, carrying from `same` (the same flow as held) what the change does not say. */
function changed(same: FlowChangedV | undefined, c: agora.v1.FlowChanged.$Properties, state: FlowState,
  version: bigint, sha: string, writer: string, atMs: number): FlowChangedV {
  const statement = statementOf(c.statement);
  // The same text can be installed again with different assignments. A budget pause alone can inherit its pins.
  const pins = statement && c.specialistPins?.length ? c.specialistPins.map(p => ({
    slot: p.slot ?? '', id: String(p.role?.id ?? 0), revision: String(p.role?.revision ?? 0), run: hex(p.runId ?? new Uint8Array()),
  })) : state === 'budget_spent' && same?.sha === sha && same.teamVersion === version.toString() ? same.pins : undefined;
  return { ...(pins ? { pins } : {}), projectId: c.projectId ?? '', writer, name: c.name ?? '', sha, state, teamVersion: version.toString(), atMs,
    // A stop or end of the same flow keeps what its enable said.
    ...(statement ? { statement } : same?.sha === sha && same.statement ? { statement: same.statement } : {}),
    // A fresh enable starts over. Only the same activation's Stop can retain its last reported task total.
    ...(state === 'stopped' && same?.sha === sha && same.teamVersion === version.toString() && same.use
      ? { stoppedTasks: same.use.tasks } : {}),
    // ADR-0176: a budget pause is still in force.
    ...(state === 'budget_spent' && same?.sha === sha && same.use ? { use: same.use } : {}) };
}

/** ADR-0176 (agent-224): a writer's count of its flow's use, applied only under the flow this window holds in force for that board,
 * named by the same hash: a count for no flow, another version or an ended one is dropped. */
export function applyFlowUse(flows: Map<string, FlowChangedV>, producer: string, c: agora.v1.FlowUseChanged.$Properties): boolean {
  if (!c.projectId || c.flowSha256?.length !== 32 || !c.use) return false;
  const key = keyOf(c.projectId, producer === 'hub' ? '' : producer);
  const held = flows.get(key);
  const sha = hex(c.flowSha256);
  const use = { tasks: c.use.tasksTaken ?? 0, checksThisHour: c.use.checksThisHour ?? 0 };
  // ADR-0169 Amendment D (t-11088 c1): a flow beside the last one keeps its own count.
  const at = held && held.sha !== sha ? (held.beside ?? []).findIndex((f) => f.sha === sha && inForce(f)) : -1;
  if (held && at >= 0) {
    flows.set(key, { ...held, beside: held.beside!.map((f, i) => (i === at ? { ...f, use } : f)) });
    return true;
  }
  if (!held || held.sha !== sha || !inForce(held)) return false;
  flows.set(key, { ...held, use });
  return true;
}
