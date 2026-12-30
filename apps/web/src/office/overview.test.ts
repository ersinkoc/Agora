import { describe, expect, it } from 'vitest';
import type { BoardModel, BoardTaskModel, MessageModel } from '../net/view';
import { officeActivity, type OfficeBuilding } from './model';
import { campusOverview, campusProjects } from './overview';

const buildings: OfficeBuilding[] = [
  { id: 'm1', name: 'South', online: true, floors: [
    { id: 'project:p', projectId: 'p', name: 'Shared', tasks: [], agents: [
      { id: 'm1/1', name: 'Holly', state: 'needs-you' },
      { id: 'm1/2', name: 'Robin', state: 'idle', assigned: true },
    ] },
    { id: 'project:q', projectId: 'q', name: 'Shared', tasks: [], agents: [{ id: 'm1/3', name: 'Jack', state: 'working' }] },
  ] },
  { id: 'm2', name: 'North', online: true, floors: [
    { id: 'project:p', projectId: 'p', name: 'Shared', tasks: [], agents: [{ id: 'm2/1', name: 'Finch', state: 'idle' }] },
  ] },
  { id: 'm3', name: 'East', online: false, floors: [
    { id: 'project:p', projectId: 'p', name: 'Shared', tasks: [], agents: [{ id: 'm3/1', name: 'Lark', state: 'needs-you' }] },
  ] },
];
const projectBoard: BoardModel = { projectId: 'p', project: 'Shared', folders: [], leases: [], tasks: [
  { id: 'p/1', title: 'Waiting', status: 'open', owner: '' },
  { id: 'p/2', title: 'Check', status: 'review', owner: 'Holly' },
  { id: 'p/3', title: 'Accepted', status: 'done', owner: 'Finch' },
] };

function message(fromId: string, toId: string, atMs: number, via?: string): MessageModel {
  return { from: fromId, to: toId, fromId, toId, body: 'Hello', atMs, crossMachine: true, via };
}

describe('campus overview', () => {
  it('counts the decision once while the flow report is still on the same board', () => {
    const report: BoardTaskModel = { id: 'p/4', title: 'Check', status: 'review', owner: 'Robin',
      review: { revision: 1, state: 'pending', reviews: 't-2' } };
    const board = { ...projectBoard, tasks: [...projectBoard.tasks, report] };
    const overview = campusOverview(buildings, [board], [], new Map());
    expect(overview.tasks.review).toBe(1);
    expect(overview.work[0]).toMatchObject({ count: 2, review: 1 });
  });

  it('keeps same-named projects distinct and counts shared work once across all floors', () => {
    const projects = campusProjects(buildings, [projectBoard]);
    const project = projects.find(({ id }) => id === 'p')!;
    expect(project.buildings.map((building) => building.floors.map((floor) => floor.projectId))).toEqual([['p'], ['p'], ['p']]);
    expect(projects.find(({ id }) => id === 'q')?.buildings.map(({ id }) => id)).toEqual(['m1']);
    const overview = campusOverview(project.buildings, [projectBoard], [], new Map());
    expect(overview).toMatchObject({ online: 2, machines: 3, working: 0, idle: 1, tasks: { open: 1, claimed: 0, review: 1 } });
    expect(overview.needsYou.map(({ name }) => name)).toEqual(['Holly']);
    expect(overview.attentionByMachine.get('m1')).toBe(1);
    expect(overview.work).toEqual([{ id: 'p', name: 'Shared', count: 2, review: 1, floors: [
      { machine: 'm3', machineName: 'East', floor: 'project:p', floorName: 'Shared', agents: 1, online: false },
      { machine: 'm2', machineName: 'North', floor: 'project:p', floorName: 'Shared', agents: 1, online: true },
      { machine: 'm1', machineName: 'South', floor: 'project:p', floorName: 'Shared', agents: 2, online: true },
    ] }]);
  });

  it('lists the agents idle while they hold a task in progress, with the task, on machines that are online (audit round 4 Gap 17)', () => {
    const tasks = [{ id: 't/1', title: 'Add the usage chart', status: 'claimed' as const, owner: 'Robin', ownerId: 'm1/2' }];
    const withTask = buildings.map((building) => ({ ...building, floors: building.floors.map((floor) =>
      floor.id === 'project:p' ? { ...floor, tasks } : floor) }));
    const offline = { ...withTask[2]!, floors: [{ ...withTask[2]!.floors[0]!, agents: [{ id: 'm3/2', name: 'Wren', state: 'idle' as const, assigned: true }] }] };
    const overview = campusOverview([withTask[0]!, withTask[1]!, offline], [], [], new Map());
    expect(overview.stalled).toEqual([{ location: { machine: 'm1', floor: 'project:p', agent: 'm1/2' }, name: 'Robin', machine: 'South',
      floor: 'Shared', task: 'Add the usage chart' }]);
    // A resting agent (no task) and a working one are not stalled.
    expect(campusOverview(buildings.slice(1), [], [], new Map()).stalled).toEqual([]);
  });

  it('lists a task in progress whose agent ended, once, on the floor of the machine it ran on (Office round 5)', () => {
    const task = { id: 'p/1', title: 'Fix the login', status: 'claimed' as const, owner: 'Wren', ownerId: 'm1/9', ownerEnded: true,
      machine: { id: 'm1', name: 'South' } };
    const withTasks = (tasks: BoardTaskModel[]) => buildings.map((building) => ({ ...building, floors: building.floors.map((floor) =>
      floor.id === 'project:p' ? { ...floor, tasks } : floor) }));
    // Robin, idle with a task of its own, is stalled too; these are the rows of an agent that ended.
    const ended = (plan: OfficeBuilding[]) => campusOverview(plan, [], [], new Map()).stalled.filter((row) => row.ended);
    // The shared board is on every machine's floor; the row stands on the floor of South, where the agent ran.
    expect(ended(withTasks([task]))).toEqual([{ location: { machine: 'm1', floor: 'project:p' },
      name: 'Wren', machine: 'South', floor: 'Shared', task: 'Fix the login', ended: 'm1/9', key: 'task:p/1' }]);
    // A machine it did not run on gives the first floor that holds the task.
    expect(ended(withTasks([{ ...task, machine: undefined }])).map((row) => row.location.machine))
      .toEqual([buildings.find((building) => building.floors.some((floor) => floor.id === 'project:p'))!.id]);
    // A holder still running, one stopped with its machine (not ended), a task open or done: none.
    for (const other of [{ ...task, ownerEnded: false }, { ...task, ownerEnded: undefined }, { ...task, status: 'done' as const }, { ...task, status: 'open' as const, ownerId: undefined }])
      expect(ended(withTasks([other]))).toEqual([]);
  });

  it('groups known cross-machine deliveries by direction and keeps their latest trace', () => {
    const latest = message('m1/1', 'm2/1', 7);
    const messages = [latest, latest, message('m2/1', 'm1/1', 6), message('m1/1', 'm2/1', 5), message('m1/3', 'm2/1', 4),
      message('m1/1', 'm2/1', 3, 'North'), message('m1/1', 'm1/2', 2), message('m1/1', 'm3/1', 1)];
    const routes = new Map(officeActivity(buildings, messages, []).map((event) => [event.key, event]));
    expect(campusOverview(buildings, [], messages, routes).connections.map(({ count }) => count)).toEqual([3, 1]);
    const project = campusProjects(buildings, []).find(({ id }) => id === 'p')!;
    expect(campusOverview(project.buildings, [], messages, routes).connections).toMatchObject([
      { from: 'South', to: 'North', count: 2, latest: { from: 'm1/1', to: 'm2/1' } },
      { from: 'North', to: 'South', count: 1 },
    ]);
  });

  it('campusProjects folds projectId across boards and building floors (F517043)', () => {
    const foldedBoards = [{
      projectId: 'github.com/acme/repo#main',
      project: 'Repo',
      tasks: [],
    }] as unknown as BoardModel[];
    const foldedBuildings = [{
      id: 'm1',
      name: 'm1',
      floors: [
        { projectId: 'github.com/Acme/Repo.git#main', name: 'Repo', rooms: [] },
        { projectId: 'github.com/other/repo#main', name: 'Other', rooms: [] },
      ],
    }] as unknown as typeof buildings;

    expect(campusProjects(foldedBuildings, foldedBoards).map((p) => [p.id, p.board, p.buildings.length])).toEqual([
      ['github.com/other/repo#main', false, 1],
      ['github.com/acme/repo#main', true, 1],
    ]);
  });
});
