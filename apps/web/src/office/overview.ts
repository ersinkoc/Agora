import type { BoardModel, MessageModel } from '../net/view';
import { foldProjectId } from '../terminal/typingGrant';
import { agentDoing, officeMessageKey, onBreak, stalled, type OfficeActivity, type OfficeBuilding, type OfficeSelection } from './model';

export function campusProjects(buildings: readonly OfficeBuilding[], boards: readonly BoardModel[]) {
  const projects = new Map(boards.map((board) => [foldProjectId(board.projectId), {
    id: board.projectId, name: board.project, board: true, buildings: [] as OfficeBuilding[],
  }]));
  for (const building of buildings) {
    for (const floor of building.floors) {
      if (!floor.projectId) continue;
      const key = foldProjectId(floor.projectId);
      let project = projects.get(key);
      if (!project) {
        project = { id: floor.projectId, name: floor.name, board: false, buildings: [] };
        projects.set(key, project);
      }
      project.buildings.push({ ...building, floors: [floor] });
    }
  }
  return [...projects.values()].sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
}

interface CampusRoute {
  key: string;
  from: string;
  to: string;
  count: number;
  latest: OfficeActivity;
}

export function campusOverview(
  buildings: readonly OfficeBuilding[],
  boards: readonly BoardModel[],
  messages: readonly MessageModel[],
  routes: ReadonlyMap<string, OfficeActivity>,
) {
  const machines = new Map(buildings.map((building) => [building.id, building]));
  const agentIds = new Set<string>();
  const needsYou: { location: OfficeSelection; name: string; machine: string; floor: string }[] = [];
  // Audit round 4 Gap 17: the agents idle while they hold a task in progress, with that task.
  // Office round 5: and the tasks in progress whose agent ended (the board's `ownerEnded`: closed, not stopped with its machine), once
  // each, on the floor of the machine it ran on (`ended` is that agent's id, `key` the task's).
  const stuck: { location: OfficeSelection; name: string; machine: string; floor: string; task?: string; ended?: string; key?: string }[] = [];
  const attentionByMachine = new Map<string, number>();
  let working = 0;
  let idle = 0;
  let online = 0;
  for (const building of buildings) {
    if (building.online) online++;
    for (const floor of building.floors) {
      for (const agent of floor.agents) {
        agentIds.add(agent.id);
        if (!building.online) continue;
        if (agent.state === 'needs-you') {
          needsYou.push({ location: { machine: building.id, floor: floor.id, agent: agent.id },
            name: agent.name, machine: building.name, floor: floor.name });
          attentionByMachine.set(building.id, (attentionByMachine.get(building.id) ?? 0) + 1);
        }
        if (stalled(agent, true)) {
          stuck.push({ location: { machine: building.id, floor: floor.id, agent: agent.id },
            name: agent.name, machine: building.name, floor: floor.name, task: agentDoing(agent, floor.tasks) });
        }
        if (agent.state === 'working') working++;
        if (onBreak(agent, true)) idle++;
      }
    }
  }

  const orphans = new Map<string, (typeof stuck)[number]>();
  for (const building of buildings) {
    for (const floor of building.floors) {
      for (const task of floor.tasks) {
        if (task.status !== 'claimed' || !task.ownerEnded || !task.ownerId) continue;
        const known = orphans.get(task.id);
        if (known && building.id !== task.machine?.id) continue;
        orphans.set(task.id, { location: { machine: building.id, floor: floor.id }, name: task.owner || task.ownerId, machine: building.name,
          floor: floor.name, task: task.title, ended: task.ownerId, key: `task:${task.id}` });
      }
    }
  }
  stuck.push(...orphans.values());

  // Where each project lives, so its work row can go straight to those floors. A project can be on several machines.
  type ProjectFloor = { machine: string; machineName: string; floor: string; floorName: string; agents: number; online: boolean };
  const floorsByProject = new Map<string, ProjectFloor[]>();
  for (const building of buildings) {
    for (const floor of building.floors) {
      if (!floor.projectId) continue;
      const key = foldProjectId(floor.projectId);
      const list = floorsByProject.get(key) ?? [];
      list.push({ machine: building.id, machineName: building.name, floor: floor.id, floorName: floor.name,
        agents: floor.agents.length, online: building.online });
      floorsByProject.set(key, list);
    }
  }
  for (const list of floorsByProject.values()) list.sort((a, b) => a.machineName.localeCompare(b.machineName) || a.floorName.localeCompare(b.floorName));

  // Count each board once and summarize its work under the project.
  const tasks = { open: 0, claimed: 0, review: 0 };
  const byProject = new Map<string, { id: string; name: string; count: number; review: number; floors: ProjectFloor[] }>();
  for (const board of boards) {
    const key = foldProjectId(board.projectId);
    const row = byProject.get(key) ?? { id: board.projectId, name: board.project, count: 0, review: 0,
      floors: floorsByProject.get(key) ?? [] };
    for (const task of board.tasks) {
      if (task.status === 'done' || (task.status === 'review' && task.review?.reviews)) continue;
      tasks[task.status]++;
      row.count++;
      if (task.status === 'review') row.review++;
    }
    if (row.count) byProject.set(key, row);
  }
  const work = [...byProject.values()].sort((a, b) => b.review - a.review || b.count - a.count || a.name.localeCompare(b.name) || a.id.localeCompare(b.id));

  const connections = new Map<string, CampusRoute>();
  const seen = new Set<string>();
  // The client's message window is ordered newest first.
  for (const message of messages) {
    const event = routes.get(officeMessageKey(message));
    if (message.via || event?.kind !== 'capsule' || seen.has(event.key) || !event.from) continue;
    if (!agentIds.has(event.from) || !agentIds.has(event.to)) continue;
    const source = event.fromMachine && machines.get(event.fromMachine);
    const target = event.toMachine && machines.get(event.toMachine);
    if (!source || !target || source.id === target.id) continue;
    seen.add(event.key);
    const key = JSON.stringify([source.id, target.id]);
    const known = connections.get(key);
    if (known) known.count++;
    else connections.set(key, { key, from: source.name, to: target.name, count: 1, latest: event });
  }
  return { online, machines: buildings.length, working, idle, needsYou, stalled: stuck, attentionByMachine, tasks, work, connections: [...connections.values()] };
}
