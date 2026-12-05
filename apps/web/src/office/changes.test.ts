import { describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import type { ApprovalModel, BoardModel } from '../net/view';
import { CHANGE_WINDOW_MS, diffChanges, mergeChanges, officeSnapshot, seedChanges } from './changes';

const agent = (id: string, state: AgentTileModel['state'], since: number): AgentTileModel =>
  ({ id, name: id, machine: 'm', workspace: '/w', state, accent: '', preview: '', since });
const board = (tasks: BoardModel['tasks']): BoardModel => ({ projectId: 'p', project: 'Project', folders: [], leases: [], tasks });
const approval = (id: string, agentId: string): ApprovalModel =>
  ({ id, node: 'm', localId: id, agentId, agentName: agentId, action: 'run', detail: '', expiresAtMs: 0 });

describe('the Office change feed', () => {
  it('seeds the changes a window can date: recent states, claimed tasks and pending requests', () => {
    const now = 100_000;
    const snapshot = officeSnapshot(
      [agent('m/a', 'working', now - 2_000), agent('m/old', 'idle', now - CHANGE_WINDOW_MS - 1)],
      [board([{ id: 't-1', title: 'Fix', status: 'claimed', owner: 'a', ownerId: 'm/a', claimAt: now - 1_000 },
        { id: 't-2', title: 'Old', status: 'claimed', owner: 'a', ownerId: 'm/a', claimAt: now - CHANGE_WINDOW_MS - 1 }])],
      [approval('m/ok', 'm/a')],
    );
    const feed = seedChanges(snapshot, now);
    expect(feed.map((change) => change.kind).sort()).toEqual(['approval', 'state', 'task']);
    expect(feed.find((change) => change.kind === 'state')?.agentId).toBe('m/a');
    expect(feed.find((change) => change.kind === 'task')?.taskId).toBe('p/t-1');
    expect(feed.every((change) => change.atMs >= now - CHANGE_WINDOW_MS || change.kind === 'approval')).toBe(true);
  });

  it('records a turned state, a moved task and a new request, and nothing when nothing moved', () => {
    const before = officeSnapshot([agent('m/a', 'working', 1)], [board([{ id: 't', title: 'Fix', status: 'open', owner: '' }])], []);
    const after = officeSnapshot([agent('m/a', 'needs-you', 2)],
      [board([{ id: 't', title: 'Fix', status: 'claimed', owner: 'a', ownerId: 'm/a' }])], [approval('m/ok', 'm/a')]);
    const changes = diffChanges(before, after, 50);
    expect(changes.map((change) => [change.kind, change.agentId, change.status])).toEqual([
      ['state', 'm/a', undefined],
      ['task', 'm/a', 'claimed'],
      ['approval', 'm/a', undefined],
    ]);
    expect(diffChanges(after, after, 60)).toEqual([]);
  });

  it('keeps one entry per change, newest first, bounded', () => {
    const one = { key: 'state:a:idle:1', kind: 'state' as const, atMs: 1, agentId: 'm/a', state: 'idle' as const };
    const two = { key: 'task:p/t:done:2', kind: 'task' as const, atMs: 2, taskId: 'p/t', status: 'done' as const };
    const three = { key: 'approval:m/ok', kind: 'approval' as const, atMs: 3, agentId: 'm/a' };
    expect(mergeChanges([one, two], [two, three], 2).map((change) => change.key)).toEqual(['approval:m/ok', 'task:p/t:done:2']);
    expect(mergeChanges([one], [one], 5)).toEqual([one]);
  });
});
