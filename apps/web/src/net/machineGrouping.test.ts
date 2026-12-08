import { describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import { groupFleet } from './fleet';
import type { MachineModel } from './view';
import { byMachine } from '../phone/nav';

const listed: MachineModel = { id: 'listed', name: 'workstation', online: true, os: 'linux', agentsRunning: 0, lastSeenMs: 0 };
const agent: AgentTileModel = { id: 'workstation/a1', name: 'Agent', machine: 'Old laptop', accent: '', workspace: 'w', state: 'working', preview: '' };

const groupings = {
  desktop: (fleet: AgentTileModel[]) => new Map(groupFleet(fleet, [listed], 'machine').map((g) => [g.key, g.agents.map((a) => a.id)])),
  phone: (fleet: AgentTileModel[]) => new Map(byMachine(fleet, [listed]).map((g) => [g.id, g.agents.map((a) => a.id)])),
};

describe.each(Object.entries(groupings))('%s fleet machine grouping', (_surface, group) => {
  it.each([
    ['the agent machine ID', { machineId: 'workstation' }],
    ['the workspace machine ID', { workspaceRef: { node: 'workstation', id: 'w' } }],
  ] as const)('does not match %s against another machine’s display name', (_label, binding) => {
    const groups = group([{ ...agent, ...binding }]);
    expect(groups.get('listed')).toEqual([]);
    expect(groups.get('workstation')).toEqual([agent.id]);
  });

  it('uses a matching display name when the agent has no machine ID', () => {
    const groups = group([{ ...agent, machine: listed.name }]);
    expect(groups.get('listed')).toEqual([agent.id]);
    expect(groups.has('workstation')).toBe(false);
  });

  it('uses a matching ID even if the display name differs', () => {
    const groups = group([{ ...agent, machineId: listed.id }]);
    expect(groups.get('listed')).toEqual([agent.id]);
  });
});
