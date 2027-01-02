import { machineKey, type AgentTileModel, type UiState } from '../model';
import { foldProjectId } from '../terminal/typingGrant';
import { taskSignals } from '../net/fleetMap';
import { clipText } from './changes';
import { activityText } from '../net/activityText';
import { boardKey, boardWriterKey, type ApprovalModel, type BoardLeaseModel, type BoardModel, type BoardTaskModel, type MachineModel, type MessageModel, type ProjectLocation } from '../net/view';

export interface OfficeAgent {
  id: string;
  name: string;
  kind?: string;
  terminal?: boolean;
  parentId?: string;
  state: UiState;
  /** t-19505: idle, and programs it started still work. */
  background?: true;
  assigned?: boolean;
  /** Office round 5: how many tasks in progress it holds, on its project's board (`assigned` is this above 0). */
  held?: number;
}

export interface OfficeFloor {
  id: string;
  board?: string;
  name: string;
  projectId?: string;
  hasBoard?: boolean;
  agents: OfficeAgent[];
  tasks: readonly BoardTaskModel[];
  /** t-3339: the files the project's agents hold (mesh leases), from its board. */
  leases?: readonly BoardLeaseModel[];
}

export interface OfficeBuilding {
  id: string;
  name: string;
  online: boolean;
  /** When the hub last heard from the machine (0: never); an offline building says how stale its picture is. */
  lastSeenMs?: number;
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
      const projectKey = floor.projectId ? foldProjectId(floor.projectId) : undefined;
      for (const agent of floor.agents) {
        agents.set(agent.id, { agent, machine: building.id, project: projectKey });
        const key = JSON.stringify([projectKey, agent.id.split('/').at(-1)]);
        local.set(key, local.has(key) ? undefined : agent.id);
      }
    }
  }
  const inProject = (project: string, id: string) => {
    const projectKey = foldProjectId(project);
    return agents.get(id)?.project === projectKey ? id : local.get(JSON.stringify([projectKey, id]));
  };
  return { agents, inProject };
}

const byName = (a: { name: string; id: string }, b: { name: string; id: string }) =>
  a.name.localeCompare(b.name) || a.id.localeCompare(b.id);

export function officePlan(
  machines: readonly MachineModel[], fleet: readonly AgentTileModel[],
  boards: readonly BoardModel[], approvals: readonly ApprovalModel[], locations: readonly ProjectLocation[] = [],
): OfficeBuilding[] {
  const buildings: OfficeBuilding[] = machines.map(({ id, name, online, lastSeenMs }) => ({ id, name, online, lastSeenMs, floors: [] }));
  const byId = new Map(buildings.map((building) => [building.id, building]));
  const byLabel = new Map<string, OfficeBuilding | undefined>();
  for (const building of buildings) byLabel.set(building.name, byLabel.has(building.name) ? undefined : building);
  const boardsByKey = new Map(boards.map((board) => [boardKey(board), board]));
  const boardFor = (project: string, machine: string) =>
    boardsByKey.get(boardWriterKey(project, machine)) ?? boardsByKey.get(boardWriterKey(project));
  const pending = new Set(approvals.map((approval) => approval.agentId));
  const addFloor = (building: OfficeBuilding, id: string, name: string, projectId?: string) => {
    let floor = building.floors.find((entry) => entry.id === id);
    if (!floor) {
      const board = projectId ? boardFor(projectId, building.id) : undefined;
      floor = { id, name, projectId, hasBoard: !!board, ...(board ? { board: boardKey(board) } : {}), agents: [], tasks: board?.tasks ?? [], leases: board?.leases ?? [] };
      building.floors.push(floor);
    }
    return floor;
  };

  const projectFloorId = (projectId: string) => `project:${foldProjectId(projectId)}`;
  for (const agent of fleet) {
    if (agent.closed) continue;
    const enrolledId = agent.machineId ?? agent.workspaceRef?.node;
    const building = enrolledId ? byId.get(enrolledId) : byId.get(agent.id.split('/')[0] ?? '') ?? byLabel.get(machineKey(agent));
    if (!building) continue;
    const id = agent.projectId ? projectFloorId(agent.projectId) : `workspace:${agent.workspace}`;
    const board = agent.projectId ? boardFor(agent.projectId, building.id) : undefined;
    addFloor(building, id, agent.project || board?.project || agent.workspace, agent.projectId).agents.push({
      id: agent.id, name: agent.name, kind: agent.kind, terminal: agent.terminal, parentId: agent.parentId,
      state: pending.has(agent.id) ? 'needs-you' : agent.state, ...(agent.background ? { background: true } : {}),
    });
  }
  for (const location of locations) {
    const building = byId.get(location.node);
    if (building) addFloor(building, projectFloorId(location.projectId), location.name, location.projectId);
  }
  for (const board of boards) {
    if (board.writer) {
      const building = byId.get(board.writer.id);
      if (building) addFloor(building, projectFloorId(board.projectId), board.project, board.projectId);
      continue;
    }
    for (const folder of board.folders) {
      const building = byId.get(folder.nodeId);
      if (building) addFloor(building, projectFloorId(board.projectId), board.project, board.projectId);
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
        if (entry) { entry.agent.assigned = true; entry.agent.held = (entry.agent.held ?? 0) + 1; }
      }
    }
  }
  return buildings.sort(byName);
}

/** Rests in the garden: idle, no task in progress, and nothing it started still works (t-19511: that one stays at its desk). */
export function onBreak(agent: OfficeAgent, online: boolean): boolean {
  return online && agent.state === 'idle' && !agent.assigned && !agent.background;
}

/** What the counts call idle, on an online machine: who is on a break, and who stays at its desk because its programs still work, with a
 *  task in hand or without (t-19511). Only a stalled one is not. */
export function countsIdle(agent: OfficeAgent): boolean {
  return agent.state === 'idle' && !stalled(agent, true);
}

/** Audit round 4 Gap 17: work that stopped. An agent that is idle while it holds a task in progress (`assigned`: a claimed task on its
 *  project's board) is not resting: the task will not move on its own. Only on a machine that is online, whose state is live; not while
 *  programs it started still work (t-19505). */
export function stalled(agent: OfficeAgent, online: boolean): boolean {
  return online && agent.state === 'idle' && !!agent.assigned && !agent.background;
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

/** How many agents need you, work, are idle and finished, for a label that says it at a glance. Round 6 close audit gap 4: idle
 *  means what the Campus counts (`countsIdle`), so an agent idle with a task (stalled) and an unknown one are only in `total`. A tag is
 *  drawn for an online machine only. */
export interface StateCounts { needsYou: number; working: number; idle: number; finished: number; total: number }

export function stateCounts(agents: readonly OfficeAgent[]): StateCounts {
  const counts = { needsYou: 0, working: 0, idle: 0, finished: 0, total: agents.length };
  for (const agent of agents) {
    if (agent.state === 'needs-you') counts.needsYou++;
    else if (agent.state === 'working') counts.working++;
    else if (agent.state === 'finished') counts.finished++;
    else if (countsIdle(agent)) counts.idle++;
  }
  return counts;
}

export function buildingCounts(building: OfficeBuilding): StateCounts {
  return stateCounts(building.floors.flatMap((floor) => floor.agents));
}

/** t-6313 O3: a narrow campus of up to NARROW_CAMPUS_ROOM machines tags them all, with the hub and GitHub (the phone audit's 0
 *  overlaps); a larger one is drawn smaller, and only NARROW_CAMPUS_TAGS machines keep a tag (with the needs-you chip, between its
 *  title and its controls). The rest are a tap on the map or Places away, so the tags never pile over the campus. */
export const NARROW_CAMPUS_ROOM = 3;
export const NARROW_CAMPUS_TAGS = 2;

/** The buildings that keep their tag when only `max` fit: those with an agent who needs you first (online; the most waiting first),
 *  then the busiest (most working), then the campus's own order. */
export function campusTagged(buildings: readonly OfficeBuilding[], max: number): Set<string> {
  const ranked = buildings.map((building, index) => {
    const counts = buildingCounts(building);
    return { id: building.id, index, waiting: building.online ? counts.needsYou : 0, working: building.online ? counts.working : 0 };
  });
  ranked.sort((a, b) => b.waiting - a.waiting || b.working - a.working || a.index - b.index);
  return new Set(ranked.slice(0, Math.max(0, max)).map((entry) => entry.id));
}

/** One floor's row in the building rail (audit Round 2 Gap 10): its tally, the tasks in progress its agents hold and when it last
 *  changed. Office round 5: the tasks its own agents hold, not its board's: a project on several machines has one board, and every
 *  machine's floor said that board's whole count. */
export interface FloorRow { floor: OfficeFloor; counts: StateCounts; claimed: number; changedMs?: number }

/** The building rail's rows, so it answers "which floor needs me" without opening one: a floor with an agent that needs you first,
 * the rest in the building's order. `changed`: the last change seen on each floor, by floor id. */
export function floorRows(floors: readonly OfficeFloor[], changed?: ReadonlyMap<string, number>): FloorRow[] {
  const rows = floors.map((floor) => {
    const changedMs = changed?.get(floor.id);
    return {
      floor, counts: stateCounts(floor.agents), claimed: floor.agents.reduce((sum, agent) => sum + (agent.held ?? 0), 0),
      ...(changedMs !== undefined ? { changedMs } : {}),
    };
  });
  // Array.prototype.sort is stable: floors that tie keep the building's order.
  return rows.sort((a, b) => Number(b.counts.needsYou > 0) - Number(a.counts.needsYou > 0));
}

/** Which workspace an agent works in: the machine's own id for it when the agent reports one, else its folder. */
const workspaceKey = (tile: Pick<AgentTileModel, 'workspace' | 'workspaceRef'>) =>
  tile.workspaceRef ? JSON.stringify([tile.workspaceRef.node, tile.workspaceRef.id]) : JSON.stringify(['', tile.workspace]);

/** Office round 5: the agents among `agents` whose workspace another of them works in too. Their workspace's changed files are the
 *  same count on each of them, so a desk tag says it only for an agent with a workspace of its own (the floor says the shared one). */
export function sharingWorkspace(agents: readonly Pick<OfficeAgent, 'id'>[],
  tiles: ReadonlyMap<string, Pick<AgentTileModel, 'workspace' | 'workspaceRef'>>): Set<string> {
  const byWorkspace = new Map<string, string[]>();
  for (const agent of agents) {
    const tile = tiles.get(agent.id);
    if (!tile || (!tile.workspaceRef && !tile.workspace)) continue;
    const key = workspaceKey(tile);
    byWorkspace.set(key, [...(byWorkspace.get(key) ?? []), agent.id]);
  }
  return new Set([...byWorkspace.values()].filter((ids) => ids.length > 1).flat());
}

/** Office round 5 (audit round 4 Gap 16's rail): the files with changes in a floor's workspaces, each workspace counted once (two
 *  agents in one workspace share its count). */
export function floorChangedFiles(agents: readonly Pick<OfficeAgent, 'id'>[],
  tiles: ReadonlyMap<string, Pick<AgentTileModel, 'filesChanged' | 'workspace' | 'workspaceRef'>>): number {
  const byWorkspace = new Map<string, number>();
  for (const agent of agents) {
    const tile = tiles.get(agent.id);
    const files = tile?.filesChanged ?? 0;
    if (!tile || files <= 0) continue;
    byWorkspace.set(workspaceKey(tile), files);
  }
  let total = 0;
  for (const files of byWorkspace.values()) total += files;
  return total;
}

/** One project a machine holds, with the agents working on it there. A floor without a project is a workspace, not a project. */
export interface BuildingProject { id: string; name: string; agents: number }

/** What a building tag shows: up to `limit` project chips and how many it left out ("+N"). */
export function projectChips(projects: readonly BuildingProject[], limit = 2): { shown: BuildingProject[]; more: number } {
  const shown = Math.max(0, limit);
  return { shown: projects.slice(0, shown), more: Math.max(0, projects.length - shown) };
}

export function buildingProjects(building: OfficeBuilding): BuildingProject[] {
  const byId = new Map<string, BuildingProject>();
  for (const floor of building.floors) {
    if (!floor.projectId) continue;
    const key = foldProjectId(floor.projectId);
    const project = byId.get(key) ?? { id: floor.projectId, name: floor.name, agents: 0 };
    project.agents += floor.agents.length;
    byId.set(key, project);
  }
  return [...byId.values()].sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
}

/** Which desk labels a floor shows: needs you first, then working, then the rest. The Labels control picks the busiest four (the
 *  default: a cap keeps a full floor readable and says how many labels it left out), every desk's (t-3116: a floor draws at most
 *  DESK_LIMIT desks, so "All" is bounded too), only the agents that need you (capped like the busiest), or none (the rail still lists
 *  everyone). */
export type LabelMode = 'busiest' | 'every' | 'needs-you' | 'none';
export const LABEL_LIMIT = 4;
/** t-3145: a narrow stage (under 28rem) has room between its title bar and its controls for two names, the "+N" and the board's tag. */
export const NARROW_LABEL_LIMIT = 2;

/** t-5495: what the campus's and a building's tags say: their name, dot and counts (the default), the whole tag (projects, the last
 *  change, offline), or nothing but the needs-you chips (state is never hidden). A floor keeps its own LabelMode. */
export type MapLabelMode = 'compact' | 'full' | 'none';
export function mapLabelModeFrom(saved: string | null): MapLabelMode {
  return saved === 'full' || saved === 'none' ? saved : 'compact';
}

/** The Labels control's saved choice. Before t-3116 the capped mode was saved as "all", so that word still means the busiest four. */
export function labelModeFrom(saved: string | null): LabelMode {
  return saved === 'every' || saved === 'needs-you' || saved === 'none' ? saved : 'busiest';
}

/** `deskless` (t-6313 O4): agents of the floor with no desk on the map (past DESK_LIMIT); "+N" counts them too, but for the needs-you
 *  choice (each of those is drawn, pinned) and none. */
export function officeLabels(agents: readonly OfficeAgent[], mode: LabelMode, limit = LABEL_LIMIT, deskless = 0): { shown: OfficeAgent[]; more: number } {
  if (mode === 'none') return { shown: [], more: 0 };
  if (mode === 'every') limit = agents.length;
  const eligible = mode === 'needs-you' ? agents.filter((agent) => agent.state === 'needs-you') : agents;
  const rank = (agent: OfficeAgent) => agent.state === 'needs-you' ? 0 : agent.state === 'working' ? 1 : agent.state === 'idle' ? 2 : 3;
  const sorted = [...eligible].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
  const cap = Math.max(0, limit);
  return { shown: sorted.slice(0, cap), more: Math.max(0, sorted.length - cap) + (mode === 'needs-you' ? 0 : Math.max(0, deskless)) };
}

/** The first agent that needs you on a machine (or on one of its floors), in the order the map draws floors and agents: officePlan
 *  sorts both by name. An offline machine knows no live state, so it has none. */
export function needsYouTarget(building: OfficeBuilding, floorId?: string): OfficeSelection | undefined {
  if (!building.online) return undefined;
  for (const floor of building.floors) {
    if (floorId && floor.id !== floorId) continue;
    const agent = floor.agents.find((entry) => entry.state === 'needs-you');
    if (agent) return { machine: building.id, floor: floor.id, agent: agent.id };
  }
  return undefined;
}

/** Office round 5: what a held task's checkpoint (ADR-0156) says, for the close-up's task list: the first line of the holder's summary (its
 *  own words, untrusted: shown through `visible`), at most `max` characters, and when it was written; none without a summary. */
export function checkpointNote(task: Pick<BoardTaskModel, 'checkpoint'>, max = 120): { text: string; atMs?: number } | undefined {
  const line = task.checkpoint?.summary?.split('\n').map((part) => part.trim()).find((part) => part.length > 0);
  if (!line) return undefined;
  const atMs = Number(task.checkpoint?.writtenAtMs ?? 0);
  return { text: clipText(line, max), ...(atMs > 0 && atMs < 8.64e15 ? { atMs } : {}) };
}

/** What an agent's desk label says it is doing: the task it took on the project board, else what it is doing now as its machine says
 *  it (ADR-0161, `tile.activity`: a chat or adapter agent's tool call or plan step, while it runs and works), else (the demo) the
 *  first line its tile's preview holds for a chat agent. A terminal's bottom line changes with every spinner frame, so a terminal
 *  agent gets no preview line. At most about `max` characters. */
export function agentDoing(
  agent: Pick<OfficeAgent, 'id'>, tasks: readonly BoardTaskModel[], tile?: Pick<AgentTileModel, 'terminal' | 'preview' | 'activity'>, max = 44,
): string | undefined {
  const local = agent.id.split('/').at(-1);
  const task = tasks.find((entry) => entry.status === 'claimed' && (entry.ownerId === agent.id || entry.ownerId === local));
  if (!task?.title.trim() && tile?.activity) return activityText(tile.activity, max);
  const line = task?.title.trim() || (tile && tile.terminal === false
    ? tile.preview.split('\n').map((part) => part.trim()).find((part) => part.length > 0) : undefined);
  if (!line) return undefined;
  return line.length > max ? `${line.slice(0, max - 1).trimEnd()}…` : line;
}

/** Office round 5: what a "Just now" row about an agent's state says the agent does, the line its desk tag says (its task, else what
 *  it is doing now, ADR-0161), while that state is still its own and its machine is reached. None for a state it has left, an agent that needs you (its request says what it asks) or one the plan does not place. */
export function stateDoing(
  buildings: readonly OfficeBuilding[], location: OfficeSelection | undefined, state: UiState | undefined,
  tile?: Pick<AgentTileModel, 'terminal' | 'preview' | 'activity'>, max = 60,
): string | undefined {
  if (!location?.agent || !state || state === 'needs-you') return undefined;
  const building = buildings.find((entry) => entry.id === location.machine);
  const floor = building?.online ? building.floors.find((entry) => entry.id === location.floor) : undefined;
  const agent = floor?.agents.find((entry) => entry.id === location.agent);
  return floor && agent && agent.state === state ? agentDoing(agent, floor.tasks, tile, max) : undefined;
}
