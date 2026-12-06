import { describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import { handOnError, handOnOf, handOnTargets, newTransferId, transferRequest } from './taskTransfer';

const agent = (id: string, more: Partial<AgentTileModel> = {}): AgentTileModel => ({
  id, name: id, accent: '#000', machine: 'lap', machineId: 'lap', workspace: '', state: 'working', preview: '', projectId: 'p',
  runId: new Uint8Array(16).fill(2), firstRunId: '01'.repeat(16), ...more,
});
const checkpoint = { summary: 'parser done', claimRevision: 4, holderAgentId: 'a' };

describe('handing a task on at its checkpoint', () => {
  it('is offered on a machine board only, for a held card with a checkpoint, to the owner', () => {
    expect(handOnOf({ status: 'claimed', checkpoint }, 'lap', true)).toBe('offer');
    expect(handOnOf({ status: 'claimed', checkpoint }, undefined, true)).toBe('shared-not-yet');
    expect(handOnOf({ status: 'claimed' }, 'lap', true)).toBe('none');
    expect(handOnOf({ status: 'open', checkpoint }, 'lap', true)).toBe('none');
    expect(handOnOf({ status: 'claimed', checkpoint }, 'lap', false)).toBe('none');
  });

  it('goes to a running, proven agent of the project on that machine, never the holder', () => {
    const agents = [
      agent('lap/a'), agent('lap/b'), agent('desk/c', { machineId: 'desk' }), agent('lap/d', { projectId: 'q' }),
      agent('lap/e', { closed: true }), agent('lap/f', { runId: undefined }), agent('lap/g', { firstRunId: undefined }),
      agent('lap/h', { interrupted: { resumable: false } }),
    ];
    expect(handOnTargets(agents, 'p', 'lap', 'lap/a').map((a) => a.id)).toEqual(['lap/b']);
  });

  it('names the checkpoint claim, the target identity and its live run', () => {
    const id = newTransferId();
    const t = transferRequest('p', 't-1', 'lap', checkpoint, agent('lap/b'), id)!;
    expect(t).toMatchObject({ projectId: 'p', taskId: 't-1', claimRevision: 4, localBoardNodeId: 'lap', transferId: id });
    expect(t.target).toMatchObject({ nodeId: 'lap', agentId: 'b' });
    expect([...t.target!.firstRunId!]).toEqual(new Array(16).fill(1));
    expect([...t.targetRunId!]).toEqual(new Array(16).fill(2));
    expect(transferRequest('p', 't-1', 'lap', checkpoint, agent('desk/b', { machineId: 'desk' }), id)).toBeUndefined();
    expect(transferRequest('p', 't-1', 'lap', checkpoint, agent('lap/b', { firstRunId: 'zz' }), id)).toBeUndefined();
    expect(id.length).toBe(16);
    expect(id.some((b) => b !== 0)).toBe(true);
  });

  it('says each refusal in its own words', () => {
    const e = (code: string, params: Record<string, string> = {}) => handOnError({ code, params });
    expect(e('protocol.capability_missing').key).toBe('handon-not-yet');
    expect(e('protocol.invalid_message', { field: 'claim_revision' }).key).toBe('board-task-claim-changed');
    expect(e('protocol.invalid_message', { field: 'target_run_id' }).key).toBe('handon-target-gone');
    expect(e('task.checkpoint_unreachable', { missing: 'abc' })).toEqual({ key: 'handon-unreachable', args: { missing: 'abc' } });
    expect(e('task.leases_held', { paths: 'src/a.rs' })).toEqual({ key: 'handon-leases-held', args: { paths: 'src/a.rs' } });
    expect(e('task.checkpoint_missing').key).toBe('handon-no-checkpoint');
    expect(e('task.transfer_reused').key).toBe('handon-reused');
  });
});
