import { machineKey, type AgentTileModel, type UiState } from '../model';
import { taskSignals } from '../net/fleetMap';
import type { ApprovalModel, BoardModel, BoardTaskModel, MachineModel, MessageModel, ProjectLocation } from '../net/view';

export interface OfficeAgent {
  id: string;
  name: string;
  kind?: string;
  terminal?: boolean;
  parentId?: string;
  state: UiState;
  assigned?: boolean;
}

export interface OfficeFloor {
  id: string;
  name: string;
  projectId?: string;
  hasBoard?: boolean;
  agents: OfficeAgent[];
  tasks: readonly BoardTaskModel[];
}

export interface OfficeBuilding {
  id: string;
  name: string;
  online: boolean;
  floors: OfficeFloor[];
}

export interface OfficeSelection { machine: string; floor?: string; agent?: string }

export interface OfficeActivity {
  key: string;
  from?: string;
  to: string;
  fromMachine?: string;
  toMachine?: string;
  kind: 'message' | 'capsule' | 'task';
  task?: string;
}

function indexAgents(buildings: readonly OfficeBuilding[], onlyOnline: boolean) {
  const agents = new Map<string, { agent: OfficeAgent; machine: string; project?: string }>();
  const local = new Map<string, string | undefined>();
  for (const building of buildings) {
    if (onlyOnline && !building.online) continue;
    for (const floor of building.floors) {
      for (const agent of floor.agents) {
        agents.set(agent.id, { agent, machine: building.id, project: floor.projectId });
        const key = JSON.stringify([floor.projectId, agent.id.split('/').at(-1)]);
        local.set(key, local.has(key) ? undefined : agent.id);
      }
    }
  }
  const inProject = (project: string, id: string) =>
    agents.get(id)?.project === project ? id : local.get(JSON.stringify([project, id]));
  return { agents, inProject };
}

const byName = (a: { name: string; id: string }, b: { name: string; id: string }) =>
  a.name.localeCompare(b.name) || a.id.localeCompare(b.id);

export function officePlan(
  machines: readonly MachineModel[], fleet: readonly AgentTileModel[],
  boards: readonly BoardModel[], approvals: readonly ApprovalModel[], locations: readonly ProjectLocation[] = [],
): OfficeBuilding[] {
  const buildings: OfficeBuilding[] = machines.map(({ id, name, online }) => ({ id, name, online, floors: [] }));
  const byId = new Map(buildings.map((building) => [building.id, building]));
  const byLabel = new Map<string, OfficeBuilding | undefined>();
  for (const building of buildings) byLabel.set(building.name, byLabel.has(building.name) ? undefined : building);
  const boardsByProject = new Map(boards.map((board) => [board.projectId, board]));
  const pending = new Set(approvals.map((approval) => approval.agentId));
  const addFloor = (building: OfficeBuilding, id: string, name: string, projectId?: string) => {
    let floor = building.floors.find((entry) => entry.id === id);
    if (!floor) {
      const board = projectId ? boardsByProject.get(projectId) : undefined;
      floor = { id, name, projectId, hasBoard: !!board, agents: [], tasks: board?.tasks ?? [] };
      building.floors.push(floor);
    }
    return floor;
  };

  for (const agent of fleet) {
    if (agent.closed) continue;
    const enrolledId = agent.machineId ?? agent.workspaceRef?.node;
    const building = enrolledId ? byId.get(enrolledId) : byId.get(agent.id.split('/')[0] ?? '') ?? byLabel.get(machineKey(agent));
    if (!building) continue;
    const id = agent.projectId ? `project:${agent.projectId}` : `workspace:${agent.workspace}`;
    const board = agent.projectId ? boardsByProject.get(agent.projectId) : undefined;
    addFloor(building, id, agent.project || board?.project || agent.workspace, agent.projectId).agents.push({
      id: agent.id, name: agent.name, kind: agent.kind, terminal: agent.terminal, parentId: agent.parentId,
      state: pending.has(agent.id) ? 'needs-you' : agent.state,
    });
  }
  for (const location of locations) {
    const building = byId.get(location.node);
    if (building) addFloor(building, `project:${location.projectId}`, location.name, location.projectId);
  }
  for (const board of boards) {
    for (const folder of board.folders) {
      const building = byId.get(folder.nodeId);
      if (building) addFloor(building, `project:${board.projectId}`, board.project, board.projectId);
    }
  }
  for (const building of buildings) {
    building.floors.sort(byName);
    for (const floor of building.floors) floor.agents.sort(byName);
  }
  if (boards.some((board) => board.tasks.some((task) => task.status === 'claimed' && task.ownerId))) {
    const { agents, inProject } = indexAgents(buildings, false);
    for (const board of boards) {
      for (const task of board.tasks) {
        const id = task.status === 'claimed' && task.ownerId ? inProject(board.projectId, task.ownerId) : undefined;
        const entry = id ? agents.get(id) : undefined;
        if (entry) entry.agent.assigned = true;
      }
    }
  }
  return buildings.sort(byName);
}

export function onBreak(agent: OfficeAgent, online: boolean): boolean {
  return online && agent.state === 'idle' && !agent.assigned;
}

export function officeMessageKey(message: MessageModel) {
  return JSON.stringify(['message', message.atMs, message.fromId, message.toId, message.body]);
}

export function officeActivity(buildings: readonly OfficeBuilding[], messages: readonly MessageModel[], boards: readonly BoardModel[]): OfficeActivity[] {
  const { agents, inProject } = indexAgents(buildings, true);
  const out: OfficeActivity[] = [];
  for (const message of [...messages].reverse()) {
    const { fromId: from, toId: to } = message;
    const source = from ? agents.get(from) : undefined;
    const target = to ? agents.get(to) : undefined;
    // The receiver's copy alone cannot establish that the sender launched a delivery.
    if (!message.via && from && to && source && target) {
      out.push({ key: officeMessageKey(message), from, to,
        fromMachine: source.machine, toMachine: target.machine,
        kind: source.machine === target.machine ? 'message' : 'capsule' });
    }
  }
  for (const board of boards) {
    for (const signal of taskSignals([board])) {
      const to = inProject(board.projectId, signal.to);
      if (to) out.push({ key: JSON.stringify([board.projectId, signal.key]), to, kind: 'task', task: signal.words });
    }
  }
  return out;
}

export const taskColumns = ['open', 'claimed', 'review', 'done'] as const;
