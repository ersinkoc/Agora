import { describe, expect, it } from 'vitest';
import { t } from '../i18n';
import type { AgentTileModel } from '../model';
import { handOnError, handOnOf, handOnTargets, leaderOfLine, newTransferId, transferRequest } from './taskTransfer';

const agent = (id: string, more: Partial<AgentTileModel> = {}): AgentTileModel => ({
  id, name: id, accent: '#000', machine: 'lap', machineId: 'lap', workspace: '', state: 'working', preview: '', projectId: 'p',
  runId: new Uint8Array(16).fill(2), firstRunId: '01'.repeat(16), ...more,
});
const checkpoint = { summary: 'parser done', claimRevision: 4, holderAgentId: 'a' };

describe('handing a task on at its checkpoint', () => {
  it('is offered for a held card with a checkpoint, to the owner, on the shared board only where the hub takes it', () => {
    expect(handOnOf({ status: 'claimed', checkpoint }, 'lap', true)).toBe('offer');
    expect(handOnOf({ status: 'claimed', checkpoint }, undefined, true)).toBe('shared-not-yet');
    expect(handOnOf({ status: 'claimed' }, 'lap', true)).toBe('none');
    expect(handOnOf({ status: 'open', checkpoint }, 'lap', true)).toBe('none');
    expect(handOnOf({ status: 'claimed', checkpoint }, 'lap', false)).toBe('none');
    // S8b: the shared board once the hub takes it there, by the hub's own capability beside the transfer's.
    expect(handOnOf({ status: 'claimed', checkpoint }, undefined, true, true)).toBe('offer');
    expect(handOnOf({ status: 'claimed', checkpoint }, undefined, false, true)).toBe('none');
  });

  it('on the shared board goes to a running, proven agent of the project on any machine that takes it, never the holder', () => {
    const agents = [
      agent('lap/a'), agent('lap/b'), agent('desk/c', { machineId: 'desk' }), agent('old/d', { machineId: 'old' }),
      agent('desk/e', { machineId: 'desk', projectId: 'q' }), agent('desk/f', { machineId: 'desk', firstRunId: undefined }),
    ];
    expect(handOnTargets(agents, 'p', undefined, 'lap/a', new Set(['lap', 'desk'])).map((a) => a.id)).toEqual(['lap/b', 'desk/c']);
    expect(handOnTargets(agents, 'p', undefined, 'lap/a')).toEqual([]);
  });

  it('goes to a running, proven agent of the project on that machine, never the holder', () => {
    const agents = [
      agent('lap/a'), agent('lap/b'), agent('desk/c', { machineId: 'desk' }), agent('lap/d', { projectId: 'q' }),
      agent('lap/e', { closed: true }), agent('lap/f', { runId: undefined }), agent('lap/g', { firstRunId: undefined }),
      agent('lap/h', { interrupted: { resumable: false } }),
    ];
    expect(handOnTargets(agents, 'p', 'lap', 'lap/a').map((a) => a.id)).toEqual(['lap/b']);
  });

  it('matches unfolded remote project ids with the board folded project id', () => {
    const agents = [
      agent('lap/holder', { projectId: 'github.com/acme/repo#main' }),
      agent('lap/target', { projectId: 'github.com/Acme/Repo.git#main' }),
      agent('lap/other', { projectId: 'github.com/acme/other#main' }),
    ];
    expect(handOnTargets(agents, 'github.com/acme/repo#main', 'lap', 'lap/holder').map((a) => a.id)).toEqual(['lap/target']);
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
    // The shared board: no board node, the target named on its own machine.
    const shared = transferRequest('p', 't-1', undefined, checkpoint, agent('desk/b', { machineId: 'desk' }), id)!;
    expect(shared).toMatchObject({ localBoardNodeId: '', claimRevision: 4, target: { nodeId: 'desk', agentId: 'b' } });
    expect(transferRequest('p', 't-1', undefined, checkpoint, agent('desk/b', { machineId: undefined }), id)).toBeUndefined();
    expect(id.length).toBe(16);
    expect(id.some((b) => b !== 0)).toBe(true);
  });

  it('says each refusal in its own words', () => {
    const e = (code: string, params: Record<string, string> = {}) => handOnError({ code, params });
    expect(e('protocol.capability_missing').key).toBe('handon-not-yet');
    expect(e('protocol.invalid_message', { field: 'claim_revision' }).key).toBe('board-task-claim-changed');
    expect(e('protocol.invalid_message', { field: 'target_run_id' }).key).toBe('handon-target-gone');
    expect(e('task.checkpoint_unreachable', { missing: 'abc' })).toEqual({ key: 'handon-unreachable', args: { missing: 'abc' } });
    // A look that could not be made says why, never a sentence with a hole; only a Git that ran out of time says "in time".
    expect(e('task.checkpoint_unchecked', { task_id: 't-1', reason: 'timeout' })).toEqual({ key: 'handon-unchecked', args: { reason: 'timeout' } });
    expect(e('task.checkpoint_unchecked', { task_id: 't-1', reason: 'failed' })).toEqual({ key: 'handon-unchecked', args: { reason: 'failed' } });
    expect(e('task.checkpoint_unchecked', { task_id: 't-1' })).toEqual({ key: 'handon-unchecked', args: { reason: 'failed' } });
    // An older node's look that could not be made: not reachable, with nothing named missing.
    expect(e('task.checkpoint_unreachable', { missing: '' })).toEqual({ key: 'handon-unchecked', args: { reason: 'failed' } });
    expect(e('task.checkpoint_unreachable')).toEqual({ key: 'handon-unchecked', args: { reason: 'failed' } });
    expect(t('handon-unchecked', { reason: 'timeout' })).toBe('The other machine could not check its copy in time. Nothing was changed. Try again.');
    expect(t('handon-unchecked', { reason: 'failed' })).toBe('The other machine could not check its copy. Nothing was changed. Try again.');
    expect(e('task.checkpoint_ref_locked', { path: '/w/.git/refs/agora/checkpoint/74/branch.lock' }))
      .toEqual({ key: 'handon-ref-locked', args: { path: '/w/.git/refs/agora/checkpoint/74/branch.lock' } });
    expect(e('task.leases_held', { paths: 'src/a.rs' })).toEqual({ key: 'handon-leases-held', args: { paths: 'src/a.rs' } });
    expect(e('task.checkpoint_missing').key).toBe('handon-no-checkpoint');
    expect(e('task.transfer_reused').key).toBe('handon-reused');
    expect(e('task.dispatch_limited', { limit: '8' })).toEqual({ key: 'give-refused-limited', args: { limit: '8' } });
    expect(e('task.dispatch_limited')).toEqual({ key: 'give-refused-limited', args: { limit: '8' } });
    // An older hub names the transfer's own capability; the hub of S8b names what the target's machine lacks.
    expect(e('protocol.capability_missing', { capability: 'task.transfer.v1' }).key).toBe('handon-not-yet');
    expect(e('protocol.capability_missing').key).toBe('handon-not-yet');
    for (const capability of ['task.transfer.target.v1', 'task.dispatch', 'task.dispatch_ref.v1', 'board.history.v1']) {
      expect(e('protocol.capability_missing', { capability }).key).toBe('handon-machine-old');
    }
    // An agent whose terminal program takes no paste is no old machine (seen with hub and machines on one version, 2026-12-24): what Give
    // says of it. A capability this window does not know promises nothing an update would do.
    expect(e('protocol.capability_missing', { capability: 'terminal.bracketed_paste' })).toEqual({ key: 'give-refused-paste' });
    expect(e('protocol.capability_missing', { capability: 'something.new.v9' })).toEqual({ key: 'handon-machine-cannot' });
    expect(t('handon-machine-cannot')).toBe('That machine could not take the task. Nothing was changed.');
    expect(e('node.timeout', { node_id: 'desk' })).toEqual({ key: 'handon-machine-silent', args: { machine: 'desk' } });
    // t-13602: not connected is not "did not answer in time"; a lost link says to hand on again, as the same request.
    expect(e('node.offline', { node_id: 'desk' })).toEqual({ key: 'handon-machine-offline', args: { machine: 'desk' } });
    expect(e('hub.unreachable', {}).key).toBe('handon-link-lost');
    // Without the machine's name: "that machine", never a sentence that begins with an empty name.
    expect(t('handon-machine-offline', e('node.offline', {}).args)).toMatch(/^That machine is not connected\./);
    expect(t('handon-machine-silent', e('node.timeout', {}).args)).toMatch(/^That machine did not answer in time\./);
  });
});

// t-3205 S11b: a hub's TRANSFERRED line names a leader only as `leader:` and a hub-wide agent key, read as strictly as the hub reads it.
describe('the leader a hand-on line names', () => {
  it('is read strictly', () => {
    expect(leaderOfLine('leader:gamma/lead')).toBe('gamma/lead');
    for (const text of ['', undefined, null, 'leader:', 'leader:gamma', 'leader:/lead', 'leader:gamma/', 'leader:gamma/lead/x',
      'leader:gamma/lead\n', 'Leader:gamma/lead', ' leader:gamma/lead', 'owner']) {
      expect(leaderOfLine(text)).toBeUndefined();
    }
    const longest = 'a'.repeat(256);
    expect(leaderOfLine(`leader:gamma/${longest}`)).toBe(`gamma/${longest}`);
    expect(leaderOfLine(`leader:gamma/${longest}a`)).toBeUndefined();
  });
});
