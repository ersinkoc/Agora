// ADR-0073 Amendment A (t-6196): a machine named by its owner is shown by that name, with its host name and id beside it; only the
// hub's word names it, an empty name or the machine being forgotten clears it, and its agents carry the name too.
import { expect, it } from 'vitest';
import { applyEvent, emptyView, fromSnapshot, machines, tiles } from './view';

it('names a machine by its owner\'s word, with its host name beside it, and clears it', () => {
  const v = emptyView();
  let pos = 0;
  const ev = (producerId: string, body: string, value: object) => applyEvent(v, ++pos, { producerId, body, [body]: value } as Parameters<typeof applyEvent>[2]);
  ev('n1', 'nodeOnline', { nodeId: 'n1', hostname: 'workstation' });
  ev('n1', 'agentStarted', { agentId: 'agent-1', nodeId: 'n1', projectId: 'p', kind: 'shell' });
  const m = () => machines(v).find((x) => x.id === 'n1');
  expect([m()?.name, m()?.hostname]).toEqual(['workstation', undefined]);
  // A node cannot name itself.
  ev('n1', 'nodeRenamed', { nodeId: 'n1', displayName: 'Mine' });
  expect(m()?.name).toBe('workstation');
  ev('hub', 'nodeRenamed', { nodeId: 'n1', displayName: 'Build server' });
  expect([m()?.name, m()?.hostname, m()?.displayName]).toEqual(['Build server', 'workstation', 'Build server']);
  expect(tiles(v)[0]?.machine).toBe('Build server');
  ev('hub', 'nodeRenamed', { nodeId: 'n1', displayName: '' });
  expect([m()?.name, m()?.hostname]).toEqual(['workstation', undefined]);
  ev('hub', 'nodeRenamed', { nodeId: 'n1', displayName: 'Studio' });
  ev('hub', 'nodeForgotten', { nodeId: 'n1' });
  ev('hub', 'nodeLink', { nodeId: 'n1', up: true, generation: 2, reason: 1 });
  ev('n1', 'nodeOnline', { nodeId: 'n1', hostname: 'workstation' });
  expect(m()?.name).toBe('workstation');
  const s = fromSnapshot({ nodes: [{ nodeId: 'n2', hostname: 'h2', online: true, displayName: 'Render' }] } as never);
  expect(machines(s).map((x) => [x.name, x.hostname])).toEqual([['Render', 'h2']]);
});
