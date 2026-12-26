// ADR-0169 Amendment A (`TaskChanged.flow_run`): a shared card's place in its project's flow, live. The hub states it with each change of the
// card and again when only the run moved: that restatement moves the run only (the checkpoint stays). A machine's change never sets or
// clears a shared card's run.
import { describe, expect, it } from 'vitest';
import { applyEvent, boards, fromSnapshot } from './view';

const projectId = 'id:shared';
const sha = new Uint8Array(32).fill(0xab);
const RUNNING = 1;
const WAITING = 2;
const run = (stepId: string, state: number, lastNote = '') => ({ name: 'triage', flowSha256: sha, stepId, loopCount: 0, lastNote, state });
const checkpoint = { claimRevision: 8, holderAgentId: 'laptop/agent-1', summary: 'Half done', commits: ['a'.repeat(40)], branch: 'main', writtenAtMs: 1 };
const view = () => fromSnapshot({
  pos: 1,
  nodes: [{ nodeId: 'laptop', online: true }],
  agents: [{ agentId: 'laptop/agent-1', nodeId: 'laptop', running: true }],
  tasks: [{ taskId: 't-1', projectId, title: 'Port', claimedByAgentId: 'laptop/agent-1', checkpoint }],
});
const card = (v: ReturnType<typeof view>) => boards(v).find(board => board.projectId === projectId)?.tasks.find(task => task.taskId === 't-1');
const changed = (flowRun?: ReturnType<typeof run>, claimedByAgentId = 'laptop/agent-1') =>
  ({ projectId, taskId: 't-1', title: 'Port', claimedByAgentId, ...(flowRun ? { flowRun } : {}) });

describe('a shared card\'s flow run in the window', () => {
  it('is restated by the hub with the checkpoint kept, and a write that says none clears it', () => {
    const v = view();
    applyEvent(v, 2, { producerId: 'hub', body: 'taskChanged', taskChanged: changed(run('tests', RUNNING, 'The tests failed.\n\n<a href="x">boom</a>')) });
    expect(card(v)?.flowRun).toEqual({ name: 'triage', sha: 'ab'.repeat(32), stepId: 'tests', loopCount: 0, lastNote: 'The tests failed.\n\n<a href="x">boom</a>', state: 'running' });
    expect(card(v)?.checkpoint?.summary).toBe('Half done');
    applyEvent(v, 3, { producerId: 'hub', body: 'taskChanged', taskChanged: changed(run('hold', WAITING)) });
    expect(card(v)?.flowRun?.stepId).toBe('hold');
    expect(card(v)?.checkpoint?.summary).toBe('Half done');
    // A real write of the card (another holder) with no run: the run goes, and the checkpoint with the claim.
    applyEvent(v, 4, { producerId: 'hub', body: 'taskChanged', taskChanged: changed(undefined, 'laptop/agent-2') });
    expect(card(v)?.flowRun).toBeUndefined();
    expect(card(v)?.checkpoint).toBeUndefined();
  });

  it('carries the note and the check’s output as the writer says them, and one that alone changes is a change (t-13522)', () => {
    const v = view();
    const parts = (note: string, checkOutput: string) => changed({ ...run('tests', RUNNING, 'same'), note, checkOutput } as ReturnType<typeof run>);
    applyEvent(v, 2, { producerId: 'hub', body: 'taskChanged', taskChanged: parts('A.\n\nB.', '1 failed') });
    expect(card(v)?.flowRun).toMatchObject({ lastNote: 'same', note: 'A.\n\nB.', checkOutput: '1 failed' });
    applyEvent(v, 3, { producerId: 'hub', body: 'taskChanged', taskChanged: parts('A.\n\nB.', '2 failed') });
    expect(card(v)?.flowRun?.checkOutput).toBe('2 failed');
  });

  it('is restated with none when the card leaves the run, and any other field differing makes it a write', () => {
    const v = view();
    applyEvent(v, 2, { producerId: 'hub', body: 'taskChanged', taskChanged: changed(run('hold', WAITING)) });
    applyEvent(v, 3, { producerId: 'hub', body: 'taskChanged', taskChanged: changed() });
    expect(card(v)?.flowRun).toBeUndefined();
    expect(card(v)?.checkpoint?.summary).toBe('Half done');
    // The same card with its run back but a field the card does not carry (`ownerRedacted`): a write, the checkpoint gone.
    applyEvent(v, 4, { producerId: 'hub', body: 'taskChanged', taskChanged: { ...changed(run('give', RUNNING)), ownerRedacted: true } });
    expect(card(v)?.checkpoint).toBeUndefined();
  });

  it('is never set or cleared by a machine\'s change', () => {
    const v = view();
    applyEvent(v, 2, { producerId: 'hub', body: 'taskChanged', taskChanged: changed(run('hold', WAITING)) });
    applyEvent(v, 3, { producerId: 'laptop', body: 'taskChanged', taskChanged: changed(run('tests', RUNNING)) });
    applyEvent(v, 4, { producerId: 'laptop', body: 'taskChanged', taskChanged: changed() });
    expect(card(v)?.flowRun?.stepId).toBe('hold');
  });
});

it('takes a known pause reason from the snapshot or live writer and drops it on resume', () => {
  const flowRun = { ...run('tests', 3), pausedWhy: 'lost' };
  const v = fromSnapshot({ pos: 1, tasks: [{ taskId: 't-1', projectId, title: 'Port', flowRun }] });
  expect(card(v)?.flowRun?.pausedWhy).toBe('lost');
  const update = (pos: number, state: number, pausedWhy: string) => {
    const next = { ...flowRun, state, pausedWhy };
    applyEvent(v, pos, { producerId: 'hub', body: 'taskChanged', taskChanged: changed(next) });
    return card(v)?.flowRun;
  };
  expect(update(2, 3, 'checkout')?.pausedWhy).toBe('checkout');
  expect(update(3, RUNNING, 'lost')?.pausedWhy).toBeUndefined();
  expect(update(4, 3, '__proto__')?.pausedWhy).toBeUndefined();
  expect(update(5, 3, 'new-code')?.pausedWhy).toBeUndefined();
});
