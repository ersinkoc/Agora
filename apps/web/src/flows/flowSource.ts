// t-6005 (ADR-0169 decision 7): what the window knows of each project's flow, and what it may do with it. The wiring (S5b, after the
// node driver t-6003 S3b) fills it from `FlowChanged`, `TaskSnapshot.flow_run` and the machines' capabilities, and sends `FlowEnable` and
// `FlowStop`; until then only the demo window (`?demo-flow`) has a source. With none, nothing of flows is drawn.
import type { PlanWait } from '../net/flowPlan';
import { createContext, useContext } from 'react';
import { useHeldOverLink } from '../net/overLink';
import type { SpecialistPin } from '../net/flowEnable';
import { teamBoard, teamKey, type TeamRoleName } from '../net/team';
import { foldProjectId } from '../terminal/typingGrant';
import type { Flow, FlowBinding } from './flow';
import { useOpenDraft } from './openDrafts';

export type FlowState = 'enabled' | 'stopped' | 'budget_spent' | 'expired' | 'replaced';
/** A machine's own choice (`flow = off | give | give_and_check`, ADR-0169 decision 6), as its capabilities say. */
export type MachineFlowChoice = 'off' | 'give' | 'give_and_check';

export interface FlowMachine {
  /** The machine reported its capabilities but does not support flows. */
  unsupported?: true;
  /** Online, but still waiting for the list of supported actions after reconnecting. */
  awaiting?: true;
  id: string;
  name: string;
  choice: MachineFlowChoice;
  online?: boolean;
  os?: string;
  /** t-17060: it said whom it trusts, and this window's device is not among them: it refuses what is signed here (ADR-0020). */
  untrusted?: true;
}

export interface FlowLimits { tasks: number; stepsPerTask: number; checksPerHour: number }
export const DEFAULT_LIMITS: FlowLimits = { tasks: 10, stepsPerTask: 50, checksPerHour: 20 };
/** t-6990: what Set up a flow starts from: a first run takes few cards, so a wrong label or column costs little. */
export const SETUP_DEFAULT_LIMITS: FlowLimits = { ...DEFAULT_LIMITS, tasks: 3 };

/** The flow in force for a project, or the one that last was. */
export interface ProjectFlow {
  /** The key the window finds it by (`flowKey`): the project, and the machine whose board keeps it. */
  key: string;
  projectId: string;
  name: string;
  /** The flow's version, lowercase hex. */
  sha: string;
  state: FlowState;
  /** Its steps, read from the signed text; absent when the window could not read them. */
  flow?: Flow;
  /** F518992: that signed text, where the window holds its statement (the owner's): Change… starts from it. */
  text?: Uint8Array;
  specialists?: { text: Uint8Array; pins: readonly SpecialistPin[] };
  bindings: FlowBinding[];
  limits: FlowLimits;
  /** What of its limits is used, when the window knows it. */
  used?: { tasks?: number; checksThisHour?: number; mostSteps?: number };
  issuedAtMs: number;
  expiresAtMs: number;
  /** When its state last changed (stopped, paused, ended). */
  changedAtMs: number;
  /** Who set it up: this person, and on which device. */
  setBy?: { you: boolean; device: string };
  /** The device that signed it, where the window holds its statement (the owner's). */
  signer?: string;
  includeSkipPermissions: boolean;
  /**
   * t-6005 S5b: what the window does not know of it. `runs`: only that it runs, from the cards' runs (it was set up before this window
   * opened); `state`: its state, from a change without its statement. Either way its limits, parts, steps and end are not known, and the
   * window says so instead of showing defaults.
   */
  known?: 'runs' | 'state';
}

/** The team as Set up a flow offers it: who has each role now, and the agents a part may be given to one by one. */
export interface FlowTeam {
  version?: string;
  roles: readonly { role: TeamRoleName; agent?: { node?: string; name: string; machine: string; running: boolean; /** It runs, but the role is not given to that run (`runsAgain`). */ again?: boolean; actsFreely?: boolean } }[];
  /** `firstRun`: the agent's first run (hex), which a part given to it names (ADR-0169); absent where the window does not know it. */
  agents: readonly { node: string; agent: string; firstRun?: string; run?: string; name: string; machine: string; running: boolean; again?: boolean; actsFreely?: boolean }[];
}

export const agentChoice = (a: Pick<FlowTeam['agents'][number], 'node' | 'agent' | 'firstRun'>) =>
  JSON.stringify([a.node, a.agent, a.firstRun]);

/** What Set up a flow sends: the exact text the steps were drawn from, and the owner's choices. */
export interface FlowEnableRequest {
  text: Uint8Array;
  name: string;
  /** A confirmed assignment cannot be rebound to a newer team or downgraded to an ordinary enable. */
  specialists?: { teamVersion: string; pins: readonly SpecialistPin[] };
  bindings: FlowBinding[];
  limits: FlowLimits;
  hours: number;
  /** The issue clock time shown in the confirmation step so signed `expires_at_ms` matches the displayed clock time. */
  issuedAtMs?: number;
  includeSkipPermissions: boolean;
  /** ADR-0169 Amendment D (t-11088 c3): `''` adds the flow beside the flows in force, a flow's hash replaces that one; absent, it replaces
   *  every flow in force, as before (only that where `manyOffered` says no). */
  replaces?: string;
}

export interface FlowSource {
  /** Whether the project's board offers flows (its writer offers `flow.v1`). */
  offered: (key: string) => boolean;
  /** Facts still held for a visible machine's board while it is away, or awaiting capabilities on its new link. Never a capability. */
  lastKnown?: (key: string) => 'offline' | 'reconnecting' | undefined;
  /** The same of the board's machine alone, whether or not a flow is known: only what keeps an open draft asks it (t-18871). */
  machineAway?: (key: string) => 'offline' | 'reconnecting' | undefined;
  specialistsOffered?: (key: string) => boolean;
  flow: (key: string) => ProjectFlow | undefined;
  /** ADR-0169 Amendment D (t-11088): every flow in force on the board, in the order enabled, the one `flow` gives at the end. */
  flows?: (key: string) => readonly ProjectFlow[];
  /** ADR-0169 Amendment D (t-11088 c3): a flow may be added beside the others or replace one of them: the board's writer, and on the shared
   *  board the hub and every machine online that runs one of the project's agents (one at least), agreed `flow.many.v1`. */
  manyOffered?: (key: string) => boolean;
  /** Each machine of the project with its own choice. */
  machines: (key: string) => readonly FlowMachine[];
  /** This window may set up and stop the project's flow (the owner, with a device key). */
  owner: (key: string) => boolean;
  /** Whether the board has Review: a flow that waits for the owner's review decision runs only there (its writer refuses it otherwise). */
  review?: (key: string) => boolean;
  /** ADR-0125 Amendment C: what turns the board's Review on or off, for a shared board in the owner's window where the hub answers it;
   *  `undefined` elsewhere (a machine's own board goes by that machine's policy). */
  reviewSwitch?: (key: string) => ((enabled: boolean) => Promise<void>) | undefined;
  /** Stops the flow, or one task's run (`FlowStop`). */
  stop?: (key: string, sha: string, taskId?: string) => Promise<void>;
  /** The project's team, for Who does each part. */
  team?: (key: string) => FlowTeam;
  /** Opens the start of an agent for a role (the Team page's), for a part nobody runs. */
  startRole?: (key: string, role: TeamRoleName) => void;
  /** Signs and sends the flow (`FlowEnable`); rejects with the writer's refusal code. */
  enable?: (key: string, request: FlowEnableRequest) => Promise<void>;
  /** Forgets a flow that ended, so the board's line goes. */
  dismiss?: (key: string) => void;
  /** Human project name for a flow key, shown in the signing confirmation. */
  project?: (key: string) => string | undefined;
  /** This device's human name, shown in the signing confirmation. */
  device?: string;
  /** Live count of open board tasks matching a take step's column and optional label (t-6976). */
  matchingTasks?: (key: string, column: 'todo' | 'blocked', label?: string) => number;
  /** Eligible cards left in Backlog, or unknown where this board does not keep a To do stage. */
  backlogTasks?: (key: string, label?: string) => number | undefined;
  /** t-15884: the plan limit that keeps a part of the flow without a free agent at `now`, when the window can tell. */
  planLimit?: (flow: ProjectFlow, slot: string, now: number) => PlanWait | undefined;
  /** t-17060: the machines the flow's parts run on that said whom they trust, the device that signed it not among them: they refuse to
   *  give or check for it, so it does nothing there while its writer says it runs. With a `slot`: the machines of that part, and only
   *  when every agent it could go to now is on one, so nobody can take the task. */
  untrusted?: (flow: ProjectFlow, slot?: string) => readonly string[];
  /** t-17233: the machine of the agent `agentId` while it is not connected, when that agent does the part `slot`: a check runs there. A
   *  fact the window knows, not the writer's reason for waiting. */
  offlineHolder?: (flow: ProjectFlow, slot: string, agentId: string) => string | undefined;
  /** True when every running agent of the flow's parts is on such a machine: nothing of the flow can go on. */
  standsStill?: (flow: ProjectFlow) => boolean;
  /** Re-renders on a change. */
  version: number;
  /** F518993: the window's link is away: this is the last live source with nothing it may send (no enable, stop, dismiss, Review switch
   *  or start), kept so an open Set up and its words stay until the link is back. */
  away?: true;
  /** A fixed clock (the gallery's); absent: the hub's. */
  now?: number;
}

export const FlowContext = createContext<FlowSource | undefined>(undefined);

/**
 * The key a board's flow is found by: as its team (a flow is kept with the team, ADR-0169), the project for the hub's board and the
 * project with its machine for a machine's own board. `undefined` where this copy of the project shows no team, so no flow.
 */
export function flowKey(board: { projectId: string; writer?: { id: string }; teamWriter?: string | null }): string | undefined {
  const target = teamBoard(board);
  if (!target) return undefined;
  return target.writer ? teamKey(target.projectId, target.writer.id) : foldProjectId(target.projectId);
}

/** The project and the board's writer (empty: the hub) a key names. */
export function flowKeyParts(key: string): { projectId: string; writer: string } {
  if (!key.startsWith('[')) return { projectId: key, writer: '' };
  try {
    const [projectId, writer] = JSON.parse(key) as [string, string];
    return { projectId, writer };
  } catch { return { projectId: key, writer: '' }; }
}

/** The project's flow and whether flows are offered at all; with several flows in force (ADR-0169 Amendment D), `flows` lists them. */
export function useProjectFlow(key: string | undefined): { source?: FlowSource; offered: boolean; readable: boolean; flow?: ProjectFlow; flows: readonly ProjectFlow[] } {
  const live = useContext(FlowContext);
  const draft = useOpenDraft(key);
  const held = key !== undefined && live?.lastKnown?.(key);
  // An open draft of a new flow keeps its page while the machine is away, as a known flow does; it makes no flow up.
  const away = key !== undefined && !held && draft ? live?.machineAway?.(key) : undefined;
  const source: FlowSource | undefined = live && away ? { ...live, lastKnown: (at) => (at === key ? away : live.lastKnown?.(at)) } : live;
  const known = held || away;
  if (!source || key === undefined || (!source.offered(key) && !known)) return { offered: false, readable: false, flows: [] };
  const flow = source.flow(key);
  return { source, offered: source.offered(key), readable: true, flow, flows: source.flows?.(key) ?? (flow ? [flow] : []) };
}

/** The flow a card's run belongs to, by its hash: one of the board's flows, or none this window knows. */
export const flowOfRun = (flows: readonly ProjectFlow[], flow: ProjectFlow | undefined, run: { sha: string }): ProjectFlow | undefined =>
  flows.find((f) => f.sha === run.sha) ?? (flow?.sha === run.sha ? flow : undefined);

/** F518993: `source` while the window's link is away: everything it shows, nothing it may do. A press begun before the drop finds no action
 *  to call; the fresh source of the link's return decides what is offered again. */
export function awayFlowSource(source: FlowSource): FlowSource {
  const { enable, stop: _stop, dismiss: _dismiss, startRole: _startRole, ...shown } = source;
  // Set up stays where it was offered (its button holds the open dialog), but signing sends nothing: it is refused with the lost-link words.
  return { ...shown, away: true, reviewSwitch: () => undefined, ...(enable ? { enable: () => Promise.reject('link-offline') } : {}) };
}

/** F518993: the flows' source over the window's link: the live one, else, while the link is away from this very `hub` and its view is still
 *  `shown`, the last live one with nothing it may send (net/overLink.ts). */
export function useFlowSourceOverLink(live: FlowSource | undefined, hub: object | undefined, linkLive: boolean, shown: boolean): FlowSource | undefined {
  return useHeldOverLink(live, hub, linkLive, shown, awayFlowSource);
}
