// ADR-0095 Amendment A (t-2315): a card of a board kept on one machine is given only on that machine, with the dispatch naming its
// writer, and only while the hub published that machine's link with `task.dispatch.local_writer.v1`.
import { afterEach, describe, expect, it } from 'vitest';
import type { AgentTileModel } from '../model';
import type { CommandBody } from './live';
import { canStartFor, canTake, forgetGiveSupport, givableTasks, giveCandidates, giveRequest, giveTask, LOCAL_WRITER, noteCapabilities, offersLocalGive, resendGive, type GiveTask } from './give';

afterEach(() => forgetGiveSupport());

const agent = (id: string, machineId: string): AgentTileModel =>
  ({ id: `${machineId}/${id}`, name: id, kind: 'claude', accent: '', machine: machineId, machineId, workspace: '/w', state: 'idle', preview: '', projectId: 'p' });
const local: GiveTask = { key: 'p/t-1', projectId: 'p', taskId: 't-1', project: 'p', title: 'T', writer: 'laptop' };
const shared: GiveTask = { key: 'p/t-1', projectId: 'p', taskId: 't-1', project: 'p', title: 'T' };

describe('giving a local card', () => {
  it('is offered only for a machine whose link the hub published with the writer capability', () => {
    expect(offersLocalGive('laptop')).toBe(false);
    noteCapabilities([{ id: 'laptop', capabilities: ['task.dispatch', LOCAL_WRITER] }, { id: 'old', capabilities: ['task.dispatch'] }, { id: 'unknown' }]);
    expect([offersLocalGive('laptop'), offersLocalGive('old'), offersLocalGive('unknown'), offersLocalGive('')]).toEqual([true, false, false, false]);
    // A link without `task.dispatch` takes no task at all.
    noteCapabilities([{ id: 'laptop', capabilities: [LOCAL_WRITER] }]);
    expect(offersLocalGive('laptop')).toBe(false);
    noteCapabilities([{ id: 'laptop', capabilities: ['task.dispatch', LOCAL_WRITER] }]);
    forgetGiveSupport();
    expect(offersLocalGive('laptop')).toBe(false);
  });

  it('names the writer in the dispatch; a shared card does not', () => {
    const a = agent('a1', 'laptop');
    expect(giveRequest(a, local)).toEqual({ node: 'laptop', body: { taskDispatch: { projectId: 'p', taskId: 't-1', agentId: 'a1', byUser: '', localBoardNodeId: 'laptop' } } });
    expect(giveRequest(a, shared).body.taskDispatch).not.toHaveProperty('localBoardNodeId');
  });

  it('sends nothing for an agent of another machine or a writer whose link does not carry it', async () => {
    const sent: CommandBody[] = [];
    const command = async (_: string, body: CommandBody) => { sent.push(body); return { taskDispatch: { queued: false } }; };
    expect(await giveTask(command, agent('a1', 'laptop'), local)).toEqual({ ok: false, key: 'give-failed' });
    noteCapabilities([{ id: 'laptop', capabilities: ['task.dispatch', LOCAL_WRITER] }, { id: 'desk', capabilities: ['task.dispatch', LOCAL_WRITER] }]);
    expect(await giveTask(command, agent('a2', 'desk'), local)).toEqual({ ok: false, key: 'give-failed' });
    expect(sent).toEqual([]);
    expect(await giveTask(command, agent('a1', 'laptop'), local)).toEqual({ ok: true, queued: false });
    expect(sent.map((b) => b.taskDispatch?.localBoardNodeId)).toEqual(['laptop']);
  });

  it('says the board changed when the machine no longer keeps that board', async () => {
    noteCapabilities([{ id: 'laptop', capabilities: ['task.dispatch', LOCAL_WRITER] }]);
    const refuse = async () => { throw { code: 'board.unavailable', params: { project_id: 'p' } }; };
    expect(await giveTask(refuse, agent('a1', 'laptop'), local)).toEqual({ ok: false, key: 'give-refused-local-board' });
    // A shared card keeps the general sentence.
    noteCapabilities([{ id: 'laptop', capabilities: ['task.dispatch'] }]);
    expect(await giveTask(refuse, agent('a1', 'laptop'), shared)).toEqual({ ok: false, key: 'refusal-board-unavailable' });
  });

  it('is sent again unchanged once the owner allows it', async () => {
    noteCapabilities([{ id: 'laptop', capabilities: ['task.dispatch', LOCAL_WRITER] }]);
    const sent: CommandBody[] = [];
    let first = true;
    const command = async (_: string, body: CommandBody) => {
      sent.push(body);
      if (first) { first = false; throw { code: 'approval.grant_required', params: {} }; }
      return { taskDispatch: { queued: true } };
    };
    const asked = await giveTask(command, agent('a1', 'laptop'), local);
    expect(asked.ok).toBe(false);
    const waited = !asked.ok ? asked.grant : undefined;
    expect(waited).toBeDefined();
    await resendGive(command, 'laptop', sent[0]!);
    expect(await waited).toEqual({ ok: true, queued: true });
    expect(sent[1]).toEqual(sent[0]);
    expect(sent[1]?.taskDispatch?.localBoardNodeId).toBe('laptop');
  });

  it('lists a local board\'s open cards in the palette only while its writer carries it', () => {
    const boards = [{ projectId: 'p', project: 'p', writer: { id: 'laptop' }, tasks: [{ id: 'p/t-1', taskId: 't-1', title: 'T', status: 'open' }] }];
    const agents = [agent('a1', 'laptop')];
    expect(givableTasks(boards, agents)).toEqual([]);
    noteCapabilities([{ id: 'laptop', capabilities: ['task.dispatch', LOCAL_WRITER] }]);
    expect(givableTasks(boards, agents).map((t) => t.writer)).toEqual(['laptop']);
    // An agent of the project on another machine does not make it givable.
    expect(givableTasks(boards, [agent('a2', 'desk')])).toEqual([]);
  });

  it('folds projectId in canTake, giveCandidates, and canStartFor (F517039)', () => {
    const match = { ...agent('a1', 'laptop'), projectId: 'github.com/Acme/Repo.git#main' };
    const other = { ...agent('a2', 'laptop'), projectId: 'github.com/other/repo#main' };
    expect(canTake(match, 'github.com/acme/repo#main')).toBe(true);
    expect(canTake(other, 'github.com/acme/repo#main')).toBe(false);
    expect(giveCandidates([match, other], 'github.com/acme/repo#main').map((c) => c.agent.id)).toEqual(['laptop/a1']);

    const projects = [{ node: 'laptop', projectId: 'github.com/Acme/Repo.git#main' }];
    const machines = [{ id: 'laptop', online: true }];
    expect(canStartFor(projects, machines, 'github.com/acme/repo#main')).toBe(true);
    expect(canStartFor(projects, machines, 'github.com/other/repo#main')).toBe(false);
  });
});
