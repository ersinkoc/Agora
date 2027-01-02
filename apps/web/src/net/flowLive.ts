// t-6005 S5b (ADR-0169 decisions 5 to 7): a project's flow as a live window knows it, and the owner's FlowEnable and FlowStop to the
// board's writer. One function, `flowOf`, says what the window knows of a board's flow, best source first:
//   (i) the last `FlowChanged` seen since this window opened, else the flow in force its snapshot carried (`Snapshot.flows`, kept
//       as a change at no time): the owner's full window gets its statement (parts, limits, end), every other window its name,
//       version and state;
//   (ii) the cards' `TaskSnapshot.flow_run`: a flow is running, by its name and version, and nothing more.
import type { agora } from '../gen/agora.js';
import { blockedByFlow, type Flow, type FlowBinding, type TaskFlowRun } from '../flows/flow';
import { readFlow } from '../flows/flowRead';
import { DEFAULT_LIMITS, flowKey, flowKeyParts, type FlowEnableRequest, type FlowSource, type FlowTeam, type MachineFlowChoice, type ProjectFlow } from '../flows/flowSource';
import type { FlowChangedV } from './flowRun';
import { FLOW_CAPABILITY, FLOW_CHECK_CAPABILITY, FLOW_GIVE_CAPABILITY, FLOW_MANY_CAPABILITY, FLOW_SPECIALISTS_CAPABILITY, flowStop, type SpecialistEnableRequest, type FlowBindingFields, type FlowEnableRequestFields } from './flowEnable';
import { actsFreely } from '../components/sessionChoice';
import type { AgentTileModel, SessionModel } from '../model';
import type { View } from './view';
import { planWait } from './flowPlan';
import type { QuotaObs } from './quota';
import { refusalKey } from './refusal';
import { mayBeDone } from './errorText';
import { sameProject } from '../terminal/typingGrant';
import { runsAgain, teamKey, teamRows, type TeamAgentLike, type TeamRoleName, type TeamV } from './team';
import { BOARD_STAGE_CAPABILITY } from './boardEdit';
import { STAGE_TODO } from '../components/boardColumns';

// The steps read from a statement's text, once per text: every card's run line asks for its flow on each render, and the view keeps the
// same bytes until the flow changes.
const readSteps = new WeakMap<Uint8Array, Flow | null>();
function stepsOf(text: Uint8Array): Flow | undefined {
  let flow = readSteps.get(text);
  if (flow === undefined) {
    const read = readFlow(text);
    flow = read.ok ? read.flow : null;
    readSteps.set(text, flow);
  }
  return flow ?? undefined;
}

/** A flow as its writer's last change `c` left it. */
function fromChange(key: string, projectId: string, c: FlowChangedV, me?: { id: string; name: string }): ProjectFlow {
    const s = c.statement;
    const flow = s ? stepsOf(s.text) : undefined;
    return {
      key, projectId, name: c.name || flow?.name || '', sha: c.sha, state: c.state, ...(flow ? { flow } : {}), ...(s ? { text: s.text } : {}),
      ...(s && c.pins ? { specialists: { text: s.text, pins: c.pins } } : {}),
      bindings: s?.bindings ?? [], limits: s?.limits ?? DEFAULT_LIMITS, issuedAtMs: s?.issuedAtMs ?? 0, expiresAtMs: s?.expiresAtMs ?? 0,
      changedAtMs: c.atMs, includeSkipPermissions: !!s?.includeSkipPermissions,
      // A stopped flow has no more live counts. Its released cards cannot tell how many tasks it took.
      ...(c.state === 'stopped' && c.stoppedTasks !== undefined ? { used: { tasks: c.stoppedTasks } } : {}),
      ...(c.use && (c.state === 'enabled' || c.state === 'budget_spent') ? { used: { tasks: c.use.tasks, checksThisHour: c.use.checksThisHour } } : {}),
      // Set up from this device: named as Settings names it. Another device's name the window does not know, so it says nothing.
      ...(s && me && s.signerDeviceId === me.id ? { setBy: { you: true, device: me.name } } : {}),
      ...(s?.signerDeviceId ? { signer: s.signerDeviceId } : {}),
      ...(s ? {} : { known: 'state' as const }),
    };
}

/** What the window knows of a board's flow: from its last change, else from the cards' runs, else nothing. */
export function flowOf(key: string, changes: ReadonlyMap<string, FlowChangedV> | undefined, tasks: readonly { flowRun?: TaskFlowRun }[],
  me?: { id: string; name: string }): ProjectFlow | undefined {
  const { projectId } = flowKeyParts(key);
  const c = changes?.get(key);
  if (c) return fromChange(key, projectId, c, me);
  // (ii): runs not ended name the flow running; a flow whose runs are all paused is not known to run.
  const runs = tasks.flatMap((t) => (t.flowRun && t.flowRun.state !== 'ended' ? [t.flowRun] : []));
  const live = runs.find((r) => r.state === 'running' || r.state === 'waiting');
  if (!live) return undefined;
  return { key, projectId, name: live.name, sha: live.sha, state: 'enabled', bindings: [], limits: DEFAULT_LIMITS, issuedAtMs: 0, expiresAtMs: 0,
    changedAtMs: 0, includeSkipPermissions: false, known: 'runs' };
}

/** ADR-0169 Amendment D (t-11088 c1): every flow in force on a board, in the order enabled, the one enabled last at the end; a hub that
 *  keeps one flow, or a window it sent the last one only, lists that one. One ended is listed while it is the board's last flow. */
export function flowsOf(key: string, changes: ReadonlyMap<string, FlowChangedV> | undefined, me?: { id: string; name: string }): ProjectFlow[] {
  const { projectId } = flowKeyParts(key);
  const c = changes?.get(key);
  return c ? [...(c.beside ?? []), c].map((f) => fromChange(key, projectId, f, me)) : [];
}

/** A refusal of FlowEnable or FlowStop, as the words key the window shows. */
export function flowRefusal(error: unknown): string {
  const { code, params } = (error ?? {}) as { code?: string; params?: Record<string, string> };
  if (code === 'protocol.invalid_message' && (params?.field === 'expected_team_version' || params?.field === 'team_version')) return 'flow-refused-team-changed';
  // The team's version moved, or the flow to replace is not in force any more: one code for both.
  if (code === 'flow.stale_version') return 'flow-refused-stale';
  if (code === 'flow.not_enabled') return 'flow-refused-not-enabled';
  if (code === 'flow.budget_spent') return 'flow-refused-budget';
  if (code === 'flow.overlap') return 'flow-refused-overlap';
  if (code === 'flow.too_many') return 'flow-refused-too-many';
  if (code === 'approval.signature_invalid') return 'flow-refused-signature';
  if (code === 'auth.forbidden') return 'flow-refused-forbidden';
  if (code === 'protocol.capability_missing') {
    if (params?.capability === FLOW_SPECIALISTS_CAPABILITY) return 'flow-refused-specialists';
    if (params?.capability === FLOW_MANY_CAPABILITY) return 'flow-refused-one-flow';
    return 'flow-refused-not-offered';
  }
  if (code === 'node.offline') return 'team-refused-offline';
  if (code === 'protocol.invalid_message' && params?.field === 'flow') return 'flow-refused-flow';
  if (code === 'protocol.invalid_message' && ['pins', 'statement', 'project_id', 'flow_sha256'].includes(params?.field ?? '')) return 'flow-refused-refresh';
  return (code && refusalKey(code)) || 'flow-setup-failed';
}

/** A refused FlowStop. For one task `flow.not_enabled` says that its run is over, whether the flow goes on with others or not. */
const stopRefused = (e: unknown, taskId?: string): unknown => {
  if (mayBeDone(e)) return 'flow-stop-answer-lost';
  const refused = flowRefused(e);
  return taskId && refused === 'flow-refused-not-enabled' ? 'flow-refused-task-ended' : refused;
};

/** What this device signs, or the refusal that says it could not: a browser's key store may throw as well as answer nothing. */
async function signedHere<T>(signing: Promise<T | undefined>): Promise<T> {
  const signed = await signing.catch(() => undefined);
  if (!signed) throw 'flow-sign-enable-failed';
  return signed;
}

/** What a refused FlowEnable or FlowStop rejects with: its words key, or for a code the window has no words of its own for, the refusal
 *  itself, so the dialog can say it in the shared error words with its parameters (t-11979: a machine that cannot read a trust file
 *  names itself and the file). */
export function flowRefused(error: unknown): unknown {
  const key = flowRefusal(error);
  return key === 'flow-setup-failed' && typeof error === 'object' && error !== null ? error : key;
}

type FlowAgent = TeamAgentLike & Pick<AgentTileModel, 'kind' | 'account' | 'machineId' | 'workspaceRef'>
  & { name: string; machine: string; skipsPermissions?: boolean; session?: SessionModel; projectId?: string };

/** An enable may replace the latest flow. A stop already names the exact flow, including one beside the latest or known only by runs. */
export interface FlowCommandExpected { sha: string | undefined }

/** Pure check over the current committed View/session. Nothing from an earlier View is remembered here. */
export function flowCommandRefusal(current: {
  view: Pick<View, 'nodes' | 'flows'> | undefined;
  boards: readonly { projectId: string; writer?: { id: string }; teamWriter?: string | null }[];
  linkLive: boolean; owner: boolean; sameSession: boolean;
}, key: string, expected?: FlowCommandExpected): string | undefined {
  if (!current.linkLive || !current.view || !current.owner || !current.sameSession) return 'link-offline';
  const writer = flowKeyParts(key).writer;
  if (!writer) return;
  const machine = current.view.nodes.get(writer);
  if (!machine || machine.forgotten || !machine.online || !machine.capabilities?.includes(FLOW_CAPABILITY)) return 'flow-machine-offline';
  if (!current.boards.some(board => flowKey(board) === key)) return 'flow-machine-offline';
  if (expected && current.view.flows?.get(key)?.sha !== expected.sha) return 'flow-machine-changed';
}

export interface LiveFlowInputs<A extends FlowAgent> {
  changes?: ReadonlyMap<string, FlowChangedV>;
  boards: readonly { projectId: string; project?: string; writer?: { id: string }; teamWriter?: string | null; folders: readonly { nodeId: string }[];
    reviewEnabled?: boolean;
    tasks: readonly {
      flowRun?: TaskFlowRun;
      status?: 'open' | 'claimed' | 'review' | 'done';
      waitsOnArchived?: boolean;
      fields?: { stage?: number | null; archived?: boolean | null; waits?: boolean | null; waitsOnArchived?: boolean | null; releasedBy?: string | null; releaseReason?: string | null; labels?: readonly string[] | null } | null;
    }[] }[];
  hubCapabilities: readonly string[];
  machines: readonly { id: string; name: string; online: boolean; os?: string; capabilities?: readonly string[] }[];
  teams?: ReadonlyMap<string, TeamV>;
  agents: readonly A[];
  /** The owner's window: it alone enables and stops a flow (the writer checks it too). */
  owner: boolean;
  /** ADR-0125 Amendment C: turns a shared project's Review on or off (the owner's window, where the hub answers it). */
  setReview?: (projectId: string, enabled: boolean) => Promise<void>;
  /** ADR-0091: the plan-limit readings the window holds. */
  quota?: readonly QuotaObs[];
  /** This window's device: who set a flow up from here. */
  device?: { id: string; name: string };
  /** The devices each machine said it trusts (`NodeTrustedDevices`, ADR-0061); none for a machine that said nothing. */
  trusted?: ReadonlyMap<string, readonly string[]>;
  version: number;
  send?: (request: { node: string; body: agora.v1.CommandRequest.$Properties }) => Promise<unknown>;
  /** Rechecks the current View/session at send time, including after asynchronous signing. Holds no earlier View itself. */
  currentRefusal?: (key: string, expected?: FlowCommandExpected) => string | undefined;
  sign?: (request: FlowEnableRequestFields) => Promise<agora.v1.FlowEnable.$Properties | undefined>;
  signSpecialist?: (request: SpecialistEnableRequest) => Promise<agora.v1.SpecialistFlowEnable.$Properties | undefined>;
  startRole?: (key: string, role: TeamRoleName) => void;
  /** The ended flows hidden in this window, by key: the version and change hidden (a later change shows again). */
  dismissed?: ReadonlyMap<string, string>;
  dismiss?: (key: string, sha: string) => void;
}

/** F518993: an enable's refusal; one whose answer the link (or the machine) lost may be done, and is said so, never sent again by itself. */
const enableRefused = (e: unknown): unknown => (mayBeDone(e) ? 'flow-setup-answer-lost' : flowRefused(e));

export const machineFlowChoice = (caps: readonly string[] | undefined): MachineFlowChoice =>
  caps?.includes(FLOW_CHECK_CAPABILITY) ? 'give_and_check' : caps?.includes(FLOW_GIVE_CAPABILITY) ? 'give' : 'off';

/** The window's flow source on a live link. Nothing is offered until the board's writer offers `flow.v1`. */
/** ADR-0059 / ADR-0058: started with a launch option that skips permissions, or its current mode is one that does (the same test as the Give window). */
const actsFreelyNow = (a: { skipsPermissions?: boolean; session?: SessionModel }): boolean => !!a.skipsPermissions || actsFreely(a.session);

export function liveFlowSource<A extends FlowAgent>(o: LiveFlowInputs<A>): FlowSource {
  const boardOf = (key: string) => o.boards.find((b) => flowKey(b) === key);
  const writerOf = (key: string) => flowKeyParts(key).writer;
  const staged = (key: string): boolean => {
    const writer = writerOf(key);
    return writer ? !!o.machines.find((m) => m.id === writer)?.capabilities?.includes(BOARD_STAGE_CAPABILITY) : o.hubCapabilities.includes(BOARD_STAGE_CAPABILITY);
  };
  const matching = (key: string, column: 'todo' | 'blocked', label?: string, backlog = false): number => {
    const want = label?.trim().toLowerCase(), wantBlocked = column === 'blocked';
    const hasStage = staged(key);
    return (boardOf(key)?.tasks ?? []).filter((task) => {
      if (task.status !== 'open' || blockedByFlow(task)) return false;
      if (task.fields?.archived || task.fields?.waits || task.fields?.waitsOnArchived || task.waitsOnArchived) return false;
      if (!!task.fields?.releaseReason !== wantBlocked) return false;
      if (!wantBlocked && hasStage && (backlog ? task.fields?.stage === STAGE_TODO : task.fields?.stage !== STAGE_TODO)) return false;
      return !want || !!task.fields?.labels?.some((l) => l.trim().toLowerCase() === want);
    }).length;
  };
  const online = new Set(o.machines.filter((m) => m.online).map((m) => m.id));
  const team = (key: string): TeamV | undefined => {
    const { projectId, writer } = flowKeyParts(key);
    return o.teams?.get(teamKey(projectId, writer));
  };
  const refuses = (node: string, device: string | undefined): boolean => {
    const ids = o.trusted?.get(node);
    return !!ids && !!device && !ids.includes(device);
  };
  // The machines of the running agents a flow, or one part of it, may give to: one entry an agent.
  const partNodes = (flow: ProjectFlow, slot?: string): string[] => teamRows(team(flow.key), o.agents, online).flatMap(({ state, member: { role, identity } }) =>
    state === 'live' && flow.bindings.some((b) => (slot === undefined || b.slot === slot)
      && ('role' in b ? b.role === role : b.agent.node === identity.node && b.agent.agent === identity.agent)) ? [identity.node] : []);
  const { send, sign, signSpecialist } = o;
  const flowFor = (key: string): ProjectFlow | undefined => {
    const f = flowOf(key, o.changes, boardOf(key)?.tasks ?? [], o.device);
    return f && f.state !== 'enabled' && f.state !== 'budget_spent' && o.dismissed?.get(key) === `${f.sha}:${f.changedAtMs}` ? undefined : f;
  };
  const machineAway = (key: string): 'offline' | 'reconnecting' | undefined => {
    const writer = writerOf(key);
    if (!writer || !boardOf(key)) return;
    const machine = o.machines.find(m => m.id === writer);
    if (!machine || (machine.online && machine.capabilities !== undefined)) return;
    return machine.online ? 'reconnecting' : 'offline';
  };
  const lastKnown = (key: string) => (flowFor(key) ? machineAway(key) : undefined);
  const beforeSend = (key: string, expected?: FlowCommandExpected) => {
    const writer = writerOf(key);
    if (writer) {
      const machine = o.machines.find(m => m.id === writer);
      if (!machine?.online || !machine.capabilities?.includes(FLOW_CAPABILITY)) throw 'flow-machine-offline';
    }
    const refused = o.currentRefusal?.(key, expected);
    if (refused) throw refused;
  };
  const specialistsOffered = (key: string) => {
    const writer = writerOf(key);
    const caps = writer ? o.machines.find(m => m.id === writer && m.online)?.capabilities : o.hubCapabilities;
    return !!(o.owner && signSpecialist && o.hubCapabilities.includes(FLOW_SPECIALISTS_CAPABILITY)
      && caps?.includes(FLOW_CAPABILITY) && caps.includes(FLOW_SPECIALISTS_CAPABILITY));
  };
  // ADR-0169 Amendment D (t-11088 c3): as the writer takes an addition or a replacement. The hub's own rule for a shared board
  // (`many_flows_agreed`): every machine online that runs one of the project's agents agreed, one at least; the hub checks it again.
  const manyOffered = (key: string): boolean => {
    const writer = writerOf(key);
    if (writer) return !!o.machines.find((m) => m.id === writer && m.online)?.capabilities?.includes(FLOW_MANY_CAPABILITY);
    const project = boardOf(key)?.projectId;
    if (!project || !o.hubCapabilities.includes(FLOW_MANY_CAPABILITY)) return false;
    const ids = new Set(o.agents.filter((a) => !a.closed && a.projectId !== undefined && sameProject(a.projectId, project))
      .map((a) => a.machineId ?? a.id.slice(0, a.id.indexOf('/'))));
    const there = o.machines.filter((m) => ids.has(m.id) && m.online);
    return there.length > 0 && there.every((m) => m.capabilities?.includes(FLOW_MANY_CAPABILITY));
  };
  return {
    version: o.version,
    specialistsOffered,
    offered: (key) => {
      const writer = writerOf(key);
      return writer ? !!o.machines.find((m) => m.id === writer)?.capabilities?.includes(FLOW_CAPABILITY) : o.hubCapabilities.includes(FLOW_CAPABILITY);
    },
    lastKnown,
    machineAway,
    flow: flowFor,
    flows: (key) => flowsOf(key, o.changes, o.device),
    manyOffered,
    ...(o.dismiss ? { dismiss: (key: string) => {
      const f = flowOf(key, o.changes, boardOf(key)?.tasks ?? [], o.device);
      if (f && f.state !== 'enabled' && f.state !== 'budget_spent') o.dismiss?.(key, `${f.sha}:${f.changedAtMs}`);
    } } : {}),
    // A machine's own board gives work to that machine's agents only; the shared board to every machine with a folder of the project.
    machines: (key) => {
      const writer = writerOf(key);
      const ids = writer ? [writer] : [...new Set(boardOf(key)?.folders.map((f) => f.nodeId) ?? [])];
      return ids.flatMap((id) => {
        const m = o.machines.find((x) => x.id === id);
        return m ? [{ id, name: m.name, online: m.online, os: m.os, choice: machineFlowChoice(m.capabilities),
            ...(m.capabilities ? (!m.capabilities.includes(FLOW_CAPABILITY) ? { unsupported: true as const } : {})
              : m.online ? { awaiting: true as const } : {}),
            ...(o.owner && refuses(id, o.device?.id) ? { untrusted: true as const } : {}) }] : [];
      });
    },
    owner: () => o.owner,
    project: (key) => boardOf(key)?.project,
    ...(o.device ? { device: o.device.name } : {}),
    matchingTasks: matching,
    backlogTasks: (key, label) => staged(key) ? matching(key, 'todo', label, true) : undefined,
    review: (key) => !!boardOf(key)?.reviewEnabled,
    // ADR-0125 Amendment C: only a shared board's Review is switched here; a machine's own is that machine's policy.
    reviewSwitch: (key) => {
      const { projectId, writer } = flowKeyParts(key);
      const set = o.setReview;
      return set && !writer ? (enabled: boolean) => set(projectId, enabled) : undefined;
    },
    team: (key): FlowTeam => {
      const held = team(key);
      const rows = teamRows(held, o.agents, online);
      return {
        version: held?.version ?? '0',
        roles: rows.map((r) => ({ role: r.member.role,
          ...(r.agent ? { agent: { node: r.member.identity.node, name: r.agent.name, machine: r.agent.machine, running: r.state === 'live', ...(runsAgain(r) ? { again: true } : {}), ...(actsFreelyNow(r.agent) ? { actsFreely: true } : {}) } } : {}) })),
        agents: rows.map((r) => ({ node: r.member.identity.node, agent: r.member.identity.agent, ...(r.member.identity.firstRun ? { firstRun: r.member.identity.firstRun } : {}),
          ...(r.member.boundRun ? { run: r.member.boundRun } : {}),
          name: r.agent?.name ?? r.member.identity.agent, machine: r.agent?.machine ?? r.member.identity.node, running: r.state === 'live', ...(runsAgain(r) ? { again: true } : {}), ...(r.agent && actsFreelyNow(r.agent) ? { actsFreely: true } : {}) })),
      };
    },
    standsStill: (flow) => {
      const nodes = flow.state === 'enabled' && flow.signer ? partNodes(flow) : [];
      return nodes.length > 0 && nodes.every((node) => refuses(node, flow.signer));
    },
    untrusted: (flow, slot) => {
      if (flow.state !== 'enabled' || !flow.signer) return [];
      const nodes = partNodes(flow, slot);
      const ids = new Set(nodes.filter((node) => refuses(node, flow.signer)));
      if (slot !== undefined && nodes.some((node) => !ids.has(node))) return [];
      return o.machines.filter((m) => ids.has(m.id)).map((m) => m.name);
    },
    offlineHolder: (flow, slot, agentId) => {
      const b = flow.bindings.find((x) => x.slot === slot);
      const held = b && team(flow.key)?.members.find((m) => `${m.identity.node}/${m.identity.agent}` === agentId);
      if (!b || !('role' in b ? held?.role === b.role : `${b.agent.node}/${b.agent.agent}` === agentId)) return undefined;
      const machine = o.machines.find((m) => m.id === agentId.slice(0, agentId.indexOf('/')));
      return machine && !machine.online ? machine.name : undefined;
    },
    // t-15884: the agents the flow may give the part to are those running now; with none of them there is no limit to wait for.
    ...(o.quota ? { planLimit: (flow: ProjectFlow, slot: string, now: number) => {
      const b = flow.bindings.find((x) => x.slot === slot);
      const part = b && teamRows(team(flow.key), o.agents, online).flatMap(({ state, agent, member: { role, identity } }) =>
        agent && state === 'live' && ('role' in b ? b.role === role : b.agent.node === identity.node && b.agent.agent === identity.agent) ? [agent] : []);
      return part && planWait(part, o.agents, o.quota ?? [], now);
    } } : {}),
    ...(o.startRole ? { startRole: (key: string, role: TeamRoleName) => {
      try { beforeSend(key); } catch { return; }
      o.startRole?.(key, role);
    } } : {}),
    ...(send && o.owner ? {
      stop: async (key: string, sha: string, taskId?: string) => {
        beforeSend(key);
        const { projectId, writer } = flowKeyParts(key);
        try { await send({ node: writer, body: { flowStop: flowStop(projectId, sha, taskId ?? '') } }); } catch (e) { throw stopRefused(e, taskId); }
      },
    } : {}),
    ...(send && o.owner && sign ? {
      enable: async (key: string, r: FlowEnableRequest) => {
        const expected = { sha: o.changes?.get(key)?.sha };
        beforeSend(key, expected);
        const { projectId, writer } = flowKeyParts(key);
        const held = team(key);
        if (held?.stale) throw 'flow-refused-team-changed';
        const bindings: FlowBindingFields[] = [];
        for (const b of r.bindings) {
          if ('role' in b) bindings.push({ slot: b.slot, role: b.role });
          else if (b.agent.firstRun) bindings.push({ slot: b.slot, agent: { node: b.agent.node, agent: b.agent.agent, firstRun: b.agent.firstRun } });
          else throw 'flow-refused-agent';
        }
        if (r.replaces !== undefined && (r.specialists || !manyOffered(key))) throw 'flow-refused-one-flow';
        const request: FlowEnableRequestFields = { projectId: held?.projectId ?? projectId, name: r.name, flow: r.text, bindings, hours: r.hours,
          ...(r.replaces !== undefined ? { replaces: r.replaces } : {}),
          ...(r.issuedAtMs !== undefined ? { issuedAtMs: r.issuedAtMs } : {}),
          includeSkipPermissions: r.includeSkipPermissions, heldVersion: held?.version ?? '0',
          budget: { tasks: r.limits.tasks, stepsPerTask: r.limits.stepsPerTask, checksPerHour: r.limits.checksPerHour } };
        if (r.specialists) {
          if (!signSpecialist || !specialistsOffered(key)) throw 'flow-refused-specialists';
          if (!held || r.specialists.teamVersion !== held.version) throw 'flow-refused-team-changed';
          const rows = teamRows(held, o.agents, online);
          for (const pin of r.specialists.pins) {
            const b = bindings.find(b => b.slot === pin.slot);
            if (!b || !('agent' in b) || !rows.some(({ state, member: { identity, boundRun } }) =>
              state === 'live' && boundRun === pin.run && identity.firstRun === b.agent.firstRun
              && identity.agent === b.agent.agent && identity.node === b.agent.node)) throw 'flow-refused-agent';
            if (!o.machines.find(m => m.id === b.agent.node)?.capabilities?.includes(FLOW_SPECIALISTS_CAPABILITY)) throw 'flow-refused-specialists';
          }
          const enable = await signedHere(signSpecialist({ ...request, pins: r.specialists.pins }));
          beforeSend(key, expected);
          try { await send({ node: writer, body: { specialistFlowEnable: enable } }); } catch (e) { throw enableRefused(e); }
          return;
        }
        const enable = await signedHere(sign(request));
        beforeSend(key, expected);
        try { await send({ node: writer, body: { flowEnable: enable } }); } catch (e) { throw enableRefused(e); }
      },
    } : {}),
  };
}
