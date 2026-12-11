// t-6005 (ADR-0169 decision 7): what the window knows of each project's flow, and what it may do with it. The wiring (S5b, after the
// node driver t-6003 S3b) fills it from `FlowChanged`, `TaskSnapshot.flow_run` and the machines' capabilities, and sends `FlowEnable` and
// `FlowStop`; until then only the demo window (`?demo-flow`) has a source. With none, nothing of flows is drawn.
import { createContext, useContext } from 'react';
import type { TeamRoleName } from '../net/team';
import type { Flow, FlowBinding } from './flow';

export type FlowState = 'enabled' | 'stopped' | 'budget_spent' | 'expired' | 'replaced';
/** A machine's own choice (`flow = off | give | give_and_check`, ADR-0169 decision 6), as its capabilities say. */
export type MachineFlowChoice = 'off' | 'give' | 'give_and_check';

export interface FlowLimits { tasks: number; stepsPerTask: number; checksPerHour: number }
export const DEFAULT_LIMITS: FlowLimits = { tasks: 10, stepsPerTask: 50, checksPerHour: 20 };

/** The flow in force for a project, or the one that last was. */
export interface ProjectFlow {
  projectId: string;
  name: string;
  /** The flow's version, lowercase hex. */
  sha: string;
  state: FlowState;
  /** Its steps, read from the signed text; absent when the window could not read them. */
  flow?: Flow;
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
  includeSkipPermissions: boolean;
}

/** The team as Set up a flow offers it: who has each role now, and the agents a part may be given to one by one. */
export interface FlowTeam {
  roles: readonly { role: TeamRoleName; agent?: { name: string; machine: string; running: boolean } }[];
  agents: readonly { node: string; agent: string; name: string; machine: string; running: boolean }[];
}

/** What Set up a flow sends: the exact text the steps were drawn from, and the owner's choices. */
export interface FlowEnableRequest {
  text: Uint8Array;
  name: string;
  bindings: FlowBinding[];
  limits: FlowLimits;
  hours: number;
  includeSkipPermissions: boolean;
}

export interface FlowSource {
  /** Whether the project's board offers flows (its writer offers `flow.v1`). */
  offered: (projectId: string) => boolean;
  flow: (projectId: string) => ProjectFlow | undefined;
  /** Each machine of the project with its own choice. */
  machines: (projectId: string) => readonly { id: string; name: string; choice: MachineFlowChoice }[];
  /** This window may set up and stop the project's flow (the owner, with a device key). */
  owner: (projectId: string) => boolean;
  /** Stops the flow, or one task's run (`FlowStop`). */
  stop?: (projectId: string, sha: string, taskId?: string) => Promise<void>;
  /** The project's team, for Who does each part. */
  team?: (projectId: string) => FlowTeam;
  /** Opens the start of an agent for a role (the Team page's), for a part nobody runs. */
  startRole?: (projectId: string, role: TeamRoleName) => void;
  /** Signs and sends the flow (`FlowEnable`); rejects with the writer's refusal code. */
  enable?: (projectId: string, request: FlowEnableRequest) => Promise<void>;
  /** Forgets a flow that ended, so the board's line goes. */
  dismiss?: (projectId: string) => void;
  /** Re-renders on a change. */
  version: number;
  /** A fixed clock (the gallery's); absent: the hub's. */
  now?: number;
}

export const FlowContext = createContext<FlowSource | undefined>(undefined);

export function useFlowSource(): FlowSource | undefined {
  return useContext(FlowContext);
}

/** The project's flow and whether flows are offered at all. */
export function useProjectFlow(projectId: string): { source?: FlowSource; offered: boolean; flow?: ProjectFlow } {
  const source = useContext(FlowContext);
  if (!source || !source.offered(projectId)) return { offered: false };
  return { source, offered: true, flow: source.flow(projectId) };
}
