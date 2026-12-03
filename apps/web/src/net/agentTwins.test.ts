// Real-machine run 2026-12-03: two Shells of one project were both "shell · rose" in the window, while the terminal client called the
// second "shell · rose 2". The window now names them by the same rule: a name two agents share gets each agent's number after it.
import { expect, it } from 'vitest';
import { applyEvent, emptyView, tiles, twinNumber } from './view';

const start = (v: ReturnType<typeof emptyView>, pos: number, agentId: string, kind = 'shell') =>
  applyEvent(v, pos, { producerId: 'white', body: 'agentStarted', agentStarted: { agentId, nodeId: 'white', projectId: 'p', kind, worktreeId: '' } });

it('numbers two agents whose kind and colour read the same, and only those', () => {
  const v = emptyView();
  start(v, 1, 'agent-1');
  const first = tiles(v)[0]?.name ?? '';
  // Another Shell that draws the same colour (the colour comes from the agent's id).
  let n = 2;
  for (;; n++) {
    const probe = emptyView();
    start(probe, 1, `agent-${n}`);
    if (tiles(probe)[0]?.name === first) break;
  }
  start(v, 2, `agent-${n}`);
  start(v, 3, 'agent-99', 'codex');
  const names = new Map(tiles(v).map((t) => [t.id, t.name]));
  expect(names.get('white/agent-1')).toBe(`${first} 1`);
  expect(names.get(`white/agent-${n}`)).toBe(`${first} ${n}`);
  expect(names.get('white/agent-99')).not.toMatch(/ 99$/);
});

it("tells an agent apart by its local id's number", () => {
  expect(twinNumber('white/agent-2')).toBe('2');
  expect(twinNumber('white/agent-10')).toBe('10');
  expect(twinNumber('white/odd')).toBe('odd');
});
