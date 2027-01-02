// ADR-0129. The same fleet always produces the same radial tree.
import type { AgentTileModel, UiState } from '../model';
import { meets, type Box } from '../office/labelPlace';
import type { MachineModel } from './view';
import { foldProjectId } from '../terminal/typingGrant';

export const EXTENT = 520;
const GROUP_RING = 230;
const AGENT_RING = 360;
const HELPER_STEP = 70;
export const AGENTS_PER_MACHINE = 24;
const MAX_DEPTH = 3;

export type MapGrouping = 'machines' | 'projects';
export type MapLabelMode = 'all' | 'busiest' | 'none';
export interface MapPoint { x: number; y: number }
export interface MapProject { id: string; name: string }
export interface MapGroup extends MapPoint { id: string; name: string; online: boolean; angle: number; hidden: number }
export interface MapAgent extends MapPoint {
  id: string; name: string; machine: string; machineName: string; group: string;
  state: UiState; accent: string; parent?: string; background?: true;
}
export interface MapEdge { from: MapPoint; to: MapPoint; kind: 'link' | 'runs' | 'helper'; dim: boolean }
export interface FleetMap { hub: MapPoint; groups: MapGroup[]; agents: MapAgent[]; edges: MapEdge[] }

const polar = (angle: number, r: number): MapPoint => ({ x: Math.round(Math.cos(angle) * r * 10) / 10, y: Math.round(Math.sin(angle) * r * 10) / 10 });
const byName = (a: MapProject, b: MapProject) => a.name.localeCompare(b.name) || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
const priority: Record<UiState, number> = { 'needs-you': 0, working: 1, idle: 2, finished: 3, unknown: 4 };

export function mapProjects(sources: readonly MapProject[], fleet: readonly AgentTileModel[]): MapProject[] {
  const projects = new Map<string, MapProject>();
  for (const project of sources) {
    if (!project.id) continue;
    const key = foldProjectId(project.id);
    if (!projects.has(key)) projects.set(key, project);
  }
  for (const agent of fleet) {
    if (!agent.closed && agent.projectId) {
      const key = foldProjectId(agent.projectId);
      if (!projects.has(key)) projects.set(key, { id: agent.projectId, name: agent.project ?? '' });
    }
  }
  return [...projects.values()];
}

export function fleetMap(
  machines: readonly MachineModel[], agents: readonly AgentTileModel[],
  grouping: MapGrouping = 'machines', projects: readonly MapProject[] = [],
): FleetMap {
  const hub = { x: 0, y: 0 };
  const out: FleetMap = { hub, groups: [], agents: [], edges: [] };
  const byId = new Map(machines.map((machine) => [machine.id, machine]));
  const byLabel = new Map([...machines].reverse().map((machine) => [machine.name, machine]));
  const machineOf = (agent: AgentTileModel) => byId.get(agent.machineId ?? '') ?? byLabel.get(agent.machine) ?? byId.get(agent.id.split('/')[0] ?? '');
  const members = new Map<string, AgentTileModel[]>();
  for (const agent of agents) {
    if (agent.closed) continue;
    const id = grouping === 'projects' ? (agent.projectId ? foldProjectId(agent.projectId) : '') : machineOf(agent)?.id;
    if (id === undefined) continue;
    const list = members.get(id) ?? [];
    list.push(agent);
    members.set(id, list);
  }
  const groups = grouping === 'machines' ? machines : mapProjects(projects, agents);
  const sorted = [...groups].sort(byName);
  if (grouping === 'projects' && members.has('')) sorted.push({ id: '', name: '' });
  const slice = (2 * Math.PI) / Math.max(1, sorted.length);

  sorted.forEach(({ id, name }, index) => {
    const angle = -Math.PI / 2 + index * slice;
    const online = grouping === 'projects' || !!byId.get(id)?.online;
    const group: MapGroup = { id, name, online, angle, hidden: 0, ...polar(angle, GROUP_RING) };
    out.groups.push(group);
    out.edges.push({ from: hub, to: group, kind: 'link', dim: !online });
    const memberKey = grouping === 'projects' && id ? foldProjectId(id) : id;
    const mine = (members.get(memberKey) ?? []).sort(byName);
    const ids = new Set(mine.map((agent) => agent.id));
    const children = new Map<string, AgentTileModel[]>();
    const roots: AgentTileModel[] = [];
    for (const agent of mine) {
      if (grouping === 'machines' && agent.parentId && agent.parentId !== agent.id && ids.has(agent.parentId)) {
        const list = children.get(agent.parentId) ?? [];
        list.push(agent);
        children.set(agent.parentId, list);
      } else {
        roots.push(agent);
      }
    }
    const before = out.agents.length;
    const place = (branch: AgentTileModel[], parent: MapGroup | MapAgent, center: number, width: number, depth: number) => {
      const shown = branch.slice(0, AGENTS_PER_MACHINE - (out.agents.length - before));
      const step = width / Math.max(1, shown.length);
      shown.forEach((agent, i) => {
        if (out.agents.length - before >= AGENTS_PER_MACHINE) return;
        const direction = center + (i - (shown.length - 1) / 2) * step;
        const machine = machineOf(agent);
        const point: MapAgent = {
          ...polar(direction, AGENT_RING + (depth - 1) * HELPER_STEP),
          id: agent.id, name: agent.name, group: id, machine: machine?.id ?? agent.machineId ?? agent.machine,
          machineName: machine?.name ?? agent.machine, state: agent.state, accent: agent.accent, background: agent.background,
          parent: depth > 1 ? parent.id : undefined,
        };
        out.agents.push(point);
        out.edges.push({ from: parent, to: point, kind: depth > 1 ? 'helper' : 'runs', dim: machine?.online === false });
        const kids = children.get(agent.id);
        if (kids && depth < MAX_DEPTH) place(kids, point, direction, step * 0.8, depth + 1);
      });
    };
    place(roots, group, angle, Math.min(slice * 0.8, Math.PI * 0.9), 1);
    group.hidden = mine.length - (out.agents.length - before);
  });
  return out;
}

export interface MapLabel extends Box { key: string; kind: 'group' | 'agent' | 'hub'; state?: UiState; direction: number }

/** Place labels in screen pixels, with the Office's label clearance. The caller supplies the node marks as obstacles. */
export function mapLabels(
  candidates: readonly MapLabel[], obstacles: readonly Box[], width: number, height: number, mode: MapLabelMode,
): MapLabel[] {
  const occupied = [...obstacles];
  const labels: MapLabel[] = [];
  const sorted = [...candidates].sort((a, b) =>
    Number(a.kind === 'agent') - Number(b.kind === 'agent') ||
    priority[a.state ?? 'unknown'] - priority[b.state ?? 'unknown']);
  for (const label of sorted) {
    if (label.kind === 'agent' && (mode === 'none' || (mode === 'busiest' && priority[label.state ?? 'unknown'] > 1))) continue;
    const fits = (box: Box) => box.x - box.w / 2 >= 4 && box.x + box.w / 2 <= width - 4 &&
      box.y - box.h / 2 >= 4 && box.y + box.h / 2 <= height - 4 &&
      !occupied.some((item) => meets(item, box));
    const turns = label.kind === 'agent' ? [0, -1, 1, -2, 2, 4] : [0, -1, 1, -2, 2, -3, 3, 4];
    const limits = label.kind === 'agent' ? [21] : [21, 33, 46, 59, 72, 85];
    let placed: MapLabel | undefined;
    for (const offset of limits) {
      for (const turn of turns) {
        const angle = label.direction + turn * Math.PI / 4;
        const dx = Math.cos(angle);
        const dy = Math.sin(angle);
        const distance = Math.min((label.w / 2 + offset) / Math.abs(dx), (label.h / 2 + offset) / Math.abs(dy));
        const box = { ...label, x: label.x + dx * distance, y: label.y + dy * distance };
        if (fits(box)) { placed = box; break; }
      }
      if (placed) break;
    }
    if (placed) {
      labels.push(placed);
      occupied.push(placed);
    }
  }
  return labels;
}

function groupOf(map: FleetMap, agent: MapAgent): MapGroup | undefined {
  return map.groups.find((group) => group.id === agent.group);
}

/** Same group: straight. Between groups: through their nodes and the hub. */
export function route(map: FleetMap, fromId: string, toId: string): MapPoint[] | undefined {
  const from = map.agents.find((agent) => agent.id === fromId);
  const to = map.agents.find((agent) => agent.id === toId);
  if (!from || !to) return undefined;
  if (from.group === to.group) return [from, to];
  const fm = groupOf(map, from);
  const tm = groupOf(map, to);
  return fm && tm ? [from, fm, map.hub, tm, to] : [from, map.hub, to];
}

/** The way from the hub to an agent, whose ID may be hub-wide or local. */
export function fromHub(map: FleetMap, id: string): MapPoint[] | undefined {
  const to = map.agents.find((agent) => agent.id === id) ?? map.agents.find((agent) => agent.id.endsWith(`/${id}`));
  if (!to) return undefined;
  const group = groupOf(map, to);
  return group ? [map.hub, group, to] : [map.hub, to];
}

/** A task given to an agent, or a handoff delivered to one, as the map moves it: a stable key and where it goes. */
export interface MapTaskSignal { key: string; to: string; words: string }

/** What the boards say was given to whom: each claimed task once per owner, each delivered handoff once. */
export function taskSignals(boards: readonly { tasks: readonly { id: string; title: string; status?: 'open' | 'claimed' | 'review' | 'done'; ownerId?: string; handoffs?: readonly { id: string; receiver: string; receiverId?: string; state: string }[] }[] }[]): MapTaskSignal[] {
  const out: MapTaskSignal[] = [];
  for (const b of boards) {
    for (const t of b.tasks) {
      // A finished task keeps its last owner on the board, but it is no longer a task being given to one.
      if (t.status !== 'done' && t.ownerId) out.push({ key: `task\u0000${t.id}\u0000${t.ownerId}`, to: t.ownerId, words: t.title });
      for (const h of t.handoffs ?? []) {
        const to = h.receiverId ?? h.receiver;
        if (h.state === 'delivered' && to) out.push({ key: `handoff\u0000${h.id}`, to, words: t.title });
      }
    }
  }
  return out;
}

/** Where along a path a moving item is at `t` (0..1), by length. */
export function along(path: readonly MapPoint[], t: number): MapPoint {
  if (path.length === 1) return path[0] as MapPoint;
  const lengths = path.slice(1).map((p, i) => Math.hypot(p.x - (path[i] as MapPoint).x, p.y - (path[i] as MapPoint).y));
  const total = lengths.reduce((a, b) => a + b, 0) || 1;
  let left = Math.min(1, Math.max(0, t)) * total;
  for (let i = 0; i < lengths.length; i++) {
    const len = lengths[i] as number;
    const a = path[i] as MapPoint;
    const b = path[i + 1] as MapPoint;
    if (left <= len || i === lengths.length - 1) {
      const f = len ? Math.min(1, left / len) : 1;
      return { x: a.x + (b.x - a.x) * f, y: a.y + (b.y - a.y) * f };
    }
    left -= len;
  }
  return path[path.length - 1] as MapPoint;
}
