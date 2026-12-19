// ADR-0060 Amendment C: an ended agent its machine still keeps (`AgentExited.restartable`, the snapshot's `restartable`) is offered
// Resume; its next start, an interruption and a machine that says nothing clear or never set it.
import { describe, expect, it } from 'vitest';
import { applyEvent, emptyView, fromSnapshot, tiles } from './view';

const ev = (v: ReturnType<typeof emptyView>, pos: number, body: string, fields: Record<string, unknown>) => applyEvent(v, pos, { producerId: 'n', body, [body]: fields } as never);

describe('an ended agent a person may bring back', () => {
  it('follows its exit, and its next start clears it', () => {
    const v = emptyView();
    ev(v, 1, 'agentStarted', { agentId: 'a', nodeId: 'n', kind: 'claude-code' });
    expect(tiles(v)[0]?.restartable).toBeUndefined();
    ev(v, 2, 'agentExited', { agentId: 'a', exitCode: 0, restartable: true, resumable: true });
    expect(tiles(v)[0]?.restartable).toEqual({ resumable: true });
    ev(v, 3, 'agentExited', { agentId: 'a', exitCode: 0, restartable: true, resumable: false });
    expect(tiles(v)[0]?.restartable).toEqual({ resumable: false });
    ev(v, 4, 'agentExited', { agentId: 'a', exitCode: 0 });
    expect(tiles(v)[0]?.restartable).toBeUndefined();
    ev(v, 5, 'agentExited', { agentId: 'a', exitCode: 0, restartable: true, resumable: true });
    ev(v, 6, 'agentStarted', { agentId: 'a', nodeId: 'n', kind: 'claude-code' });
    expect(tiles(v)[0]?.restartable).toBeUndefined();
  });

  it('comes from a snapshot for an ended agent only', () => {
    const s = fromSnapshot({ agents: [
      { agentId: 'n/a', nodeId: 'n', kind: 'claude-code', running: false, restartable: true, resumable: true },
      { agentId: 'n/b', nodeId: 'n', kind: 'claude-code', running: true, restartable: true, resumable: true },
      { agentId: 'n/c', nodeId: 'n', kind: 'claude-code', running: false },
    ] });
    const byId = new Map(tiles(s).map((t) => [t.id, t]));
    expect(byId.get('n/a')?.restartable).toEqual({ resumable: true });
    expect(byId.get('n/b')?.restartable).toBeUndefined();
    expect(byId.get('n/c')?.restartable).toBeUndefined();
  });
});
