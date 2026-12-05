import { describe, expect, it } from 'vitest';
import type { BoardModel, MessageModel } from '../net/view';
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
});
