import { describe, expect, it } from 'vitest';
import { agentsTrail, changesForProject, changesLabel, PLACES, projectNames } from './places';
import type { PanelState } from '../layout/panels';
import type { PlaceProps } from './place';

const baseState = (): PanelState => ({
  fleet: [
    {
      id: 'n1/a1',
      name: 'a1',
      project: 'Acme Repo',
      projectId: 'github.com/Acme/Repo#abc123',
      machine: 'box',
      status: 'running',
    } as unknown as PanelState['fleet'][number],
  ],
  machines: [],
  approvals: [],
  attention: [],
  changed: [],
  messages: [],
  boards: [
    {
      projectId: 'github.com/Acme/Repo#abc123',
      project: 'Acme Repo',
      tasks: [],
      shared: true,
    } as unknown as PanelState['boards'][number],
  ],
  projects: [],
  now: 0,
  link: 'live',
});

describe('places agentsTrail and board itemLabel fold projectId', () => {
  it('resolves project display name in agentsTrail across folded project ids', () => {
    const props = {
      state: baseState(),
      nav: { place: 'agents', item: undefined },
      host: { project: { id: 'github.com/acme/repo#abc123', choose: () => {} } },
    } as unknown as PlaceProps;
    expect(agentsTrail(props)).toEqual([expect.objectContaining({ label: 'Acme Repo' })]);
  });

  it('resolves board itemLabel across folded project ids and returns undefined for unrelated projects', () => {
    const boardPlace = PLACES.find((p) => p.id === 'board')!;
    const state = baseState();
    expect(boardPlace.itemLabel?.(state, 'github.com/acme/repo#abc123')).toBe('Acme Repo');
    expect(boardPlace.itemLabel?.(state, 'github.com/acme/other#abc123')).toBeUndefined();
  });

  it('keys projectNames by folded projectId so namedBoards resolves fleet name across case differences', () => {
    const fleet = [
      {
        id: 'n1/a1',
        name: 'a1',
        project: 'Acme Custom',
        projectId: 'github.com/Acme/Repo#root',
        machine: 'box',
        status: 'running',
        closed: false,
      } as unknown as PanelState['fleet'][number],
    ];
    expect(projectNames(fleet).get('github.com/acme/repo#root')).toBe('Acme Custom');

    const state = {
      ...baseState(),
      fleet,
      boards: [
        {
          projectId: 'github.com/acme/repo#root',
          project: 'repo',
          tasks: [],
          shared: true,
        } as unknown as PanelState['boards'][number],
      ],
    };
    const boardPlace = PLACES.find((p) => p.id === 'board')!;
    expect(boardPlace.itemLabel?.(state, 'github.com/acme/repo#root')).toBe('Acme Custom');
  });

  it('folds projectId in changesLabel and changesForProject (F517098)', () => {
    const state = {
      ...baseState(),
      changed: [
        {
          id: 'n1/a1',
          name: 'a1',
          project: 'Acme Repo',
          projectId: 'github.com/Acme/Repo#root',
          machine: 'box',
          status: 'running',
        } as unknown as PanelState['changed'][number],
        {
          id: 'n1/a2',
          name: 'a2',
          project: '',
          machine: 'box',
          status: 'running',
        } as unknown as PanelState['changed'][number],
      ],
    };
    expect(changesLabel(state, 'github.com/acme/repo#root')).toBe('Acme Repo');
    expect(changesForProject(state.changed, 'github.com/acme/repo#root').map((a) => a.id)).toEqual(['n1/a1']);
    expect(changesForProject(state.changed, '').map((a) => a.id)).toEqual(['n1/a2']);
  });
});
