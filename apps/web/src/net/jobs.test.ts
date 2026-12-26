// ADR-0197 (t-12005): a machine's jobs from the hub's snapshot and events, kept by the hub's own rules (agora-hub projection/jobs.rs).
import { describe, expect, it } from 'vitest';
import { ENDED_KEPT, jobOf, jobsInOrder, withFigures, withJob, type JobV } from './jobs';
import { applyEvent, emptyView, fromSnapshot, machines } from './view';

const id = (n: number) => new Uint8Array(16).fill(n);
const hexId = (n: number) => n.toString(16).padStart(2, '0').repeat(16);
const wire = (n: number, over: object = {}) => ({ jobId: id(n), agentId: 'agent-1', jobClass: 1, state: 1, position: 1, waitsFor: 3, submittedMs: 10, note: 'cargo test', ...over });
const job = (n: number, over: Partial<JobV> = {}): JobV => ({ ...jobOf(wire(n))!, ...over });

describe('a job from the wire', () => {
  it('reads a waiting job with its place and why it waits', () => {
    expect(jobOf(wire(1))).toEqual({ id: hexId(1), agentId: 'agent-1', jobClass: 'build', exclusive: false, state: 'waiting', position: 1, waitsFor: 'memory',
      submittedMs: 10, startedMs: 0, endedMs: 0, memoryPeakBytes: 0, cpuMs: 0, note: 'cargo test' });
  });

  it('keeps a place and a reason only while waiting, and an exit only once done', () => {
    const running = jobOf(wire(1, { state: 2, startedMs: 20, exit: 3 }))!;
    expect(running.position).toBeUndefined();
    expect(running.waitsFor).toBeUndefined();
    expect(running.exit).toBeUndefined();
    expect(jobOf(wire(1, { state: 3, exit: 0 }))!.exit).toBe(0);
    expect(jobOf(wire(1, { state: 3, exit: -9 }))!.exit).toBe(-9);
    expect(jobOf(wire(1, { state: 4 }))!.exit).toBeUndefined();
  });

  it('reads why it ended, its memory cap, and what it uses while it runs (t-13310, t-12005)', () => {
    const figures = { cpuPermille: 120, memoryBytes: 500, memoryPeakBytes: 700, atMs: 30 };
    const over = { reason: 'time_limit', memoryCapBytes: 900, resources: figures };
    expect(jobOf(wire(1, { state: 4, ...over }))).toMatchObject({ reason: 'time_limit', memoryCapBytes: 900 });
    expect(jobOf(wire(1, { state: 4, ...over }))!.use).toBeUndefined();
    expect(jobOf(wire(1, { state: 2, ...over }))).toMatchObject({ memoryCapBytes: 900, use: figures });
    expect(jobOf(wire(1, { state: 2, ...over }))!.reason).toBeUndefined();
    expect(Object.keys(jobOf(wire(1, { state: 4, reason: '', resources: null }))!)).toEqual(Object.keys(jobOf(wire(1, { state: 4 }))!));
  });

  it('refuses what the hub would not keep', () => {
    expect(jobOf(wire(1, { jobId: new Uint8Array(15) }))).toBeUndefined();
    expect(jobOf(wire(1, { agentId: '' }))).toBeUndefined();
    expect(jobOf(wire(1, { jobClass: 0 }))).toBeUndefined();
    expect(jobOf(wire(1, { jobClass: 9 }))).toBeUndefined();
    expect(jobOf(wire(1, { state: 0 }))).toBeUndefined();
    expect(jobOf(wire(1, { note: 'x'.repeat(201) }))).toBeUndefined();
    expect(jobOf(wire(1, { note: 'x'.repeat(200) }))).toBeDefined();
  });

  it('shows a note as visible text', () => {
    expect(jobOf(wire(1, { note: 'a\u202Eb' }))!.note).not.toContain('\u202E');
  });
});

describe('withJob', () => {
  it('replaces a job by its id', () => {
    const a = withJob(undefined, job(1))!;
    const b = withJob(a, job(1, { state: 'running', position: undefined, waitsFor: undefined, startedMs: 20 }))!;
    expect(b).toHaveLength(1);
    expect(b[0]!.state).toBe('running');
  });

  it('never opens an ended job again, never sends a running one back to wait, and never moves one to another agent', () => {
    const ended = withJob(undefined, job(1, { state: 'done', exit: 0, endedMs: 30 }))!;
    expect(withJob(ended, job(1, { state: 'running' }))![0]!.state).toBe('done');
    const running = withJob(undefined, job(2, { state: 'running', startedMs: 5 }))!;
    expect(withJob(running, job(2))![0]!.state).toBe('running');
    expect(withJob(running, job(2, { agentId: 'agent-2', state: 'done' }))![0]!).toMatchObject({ agentId: 'agent-1', state: 'running' });
  });

  it('keeps the last ended jobs, the oldest leaving first', () => {
    let list: JobV[] | undefined;
    for (let n = 1; n <= ENDED_KEPT + 3; n++) list = withJob(list, job(n, { state: 'done', exit: 0, endedMs: 100 + n }));
    list = withJob(list, job(200));
    expect(list!.filter((j) => j.state === 'done')).toHaveLength(ENDED_KEPT);
    expect(list!.some((j) => j.id === hexId(1))).toBe(false);
    expect(list!.some((j) => j.id === hexId(4))).toBe(true);
    expect(list!.some((j) => j.id === hexId(200))).toBe(true);
  });

  it('keeps at most 4 waiting jobs of one agent', () => {
    let list: JobV[] | undefined;
    for (let n = 1; n <= 5; n++) list = withJob(list, job(n, { position: n }));
    expect(list).toHaveLength(4);
    expect(withJob(list, job(9, { agentId: 'agent-2' }))).toHaveLength(5);
  });
});

describe('jobsInOrder', () => {
  it('puts running jobs first, longest running first, then waiting by place, then ended newest first', () => {
    const list = [
      job(1, { state: 'done', exit: 0, endedMs: 50 }), job(2, { position: 2 }), job(3, { state: 'running', startedMs: 40 }),
      job(4, { position: 1 }), job(5, { state: 'cancelled', endedMs: 60 }), job(6, { state: 'running', startedMs: 30 }),
    ];
    const o = jobsInOrder(list);
    expect(o.running.map((j) => j.id)).toEqual([hexId(6), hexId(3)]);
    expect(o.waiting.map((j) => j.id)).toEqual([hexId(4), hexId(2)]);
    expect(o.ended.map((j) => j.id)).toEqual([hexId(5), hexId(1)]);
  });
});

describe('in the view', () => {
  let seq = 1;
  type V = ReturnType<typeof emptyView>;
  const online = (v: V) => applyEvent(v, ++seq, { producerId: 'n1', body: 'nodeOnline', nodeOnline: { nodeId: 'n1', hostname: 'laptop', os: 'linux' } } as never);
  const start = (v: V, agentId = 'agent-1', projectId = 'p1') =>
    applyEvent(v, ++seq, { producerId: 'n1', body: 'agentStarted', agentStarted: { agentId, nodeId: 'n1', kind: 'claude-code', worktreeId: 'w', projectId } } as never);
  const change = (v: V, over: object, producerId = 'n1') => applyEvent(v, ++seq, { producerId, body: 'jobChanged', jobChanged: wire(1, over) } as never);
  const jobs = (v: V) => machines(v).find((m) => m.id === 'n1')?.jobs;

  it('keeps a job of a known agent from the machine that runs it', () => {
    const v = emptyView();
    online(v);
    change(v, {});
    expect(jobs(v)).toBeUndefined();
    start(v);
    change(v, {});
    expect(jobs(v)).toMatchObject([{ id: hexId(1), state: 'waiting' }]);
    change(v, { state: 2, startedMs: 20 }, 'n2');
    expect(jobs(v)![0]!.state).toBe('waiting');
    change(v, { state: 2, startedMs: 20 });
    expect(jobs(v)![0]!.state).toBe('running');
  });

  it('keeps a running job\'s last figures, from its own machine and agent, until it ends', () => {
    const v = emptyView();
    online(v);
    start(v);
    const said = (over: object = {}, producerId = 'n1') => applyEvent(v, ++seq, { producerId, body: 'jobResources',
      jobResources: { jobId: id(1), agentId: 'agent-1', cpuPermille: 120, memoryBytes: 500, atMs: 30, ...over } } as never);
    said();
    change(v, {});
    said();
    expect(jobs(v)![0]!.use).toBeUndefined();
    change(v, { state: 2, startedMs: 20 });
    said({ agentId: 'agent-2' }); said({ jobId: id(2) }); said({}, 'n2');
    expect(jobs(v)![0]!.use).toBeUndefined();
    said();
    expect(jobs(v)![0]!.use).toMatchObject({ cpuPermille: 120, memoryBytes: 500, atMs: 30 });
    change(v, { state: 2, startedMs: 20 });
    said({ memoryBytes: 0 }); // nothing measured: the last stays
    expect(jobs(v)![0]!.use).toMatchObject({ memoryBytes: 500 });
    change(v, { state: 4, startedMs: 20, endedMs: 40, reason: 'agent_gone' });
    said();
    expect(jobs(v)![0]).toMatchObject({ state: 'ended', reason: 'agent_gone' });
    expect(jobs(v)![0]!.use).toBeUndefined();
    expect(withFigures(undefined, {})).toBeUndefined();
  });

  it('forgets the jobs at the machine\'s start, when it is forgotten, and when the agent is forgotten or starts in another project', () => {
    const v = emptyView();
    online(v);
    start(v);
    change(v, {});
    online(v);
    expect(jobs(v)).toBeUndefined();
    change(v, {});
    start(v, 'agent-1', 'p2');
    expect(jobs(v)).toBeUndefined();
    change(v, {});
    start(v, 'agent-1', 'p2');
    expect(jobs(v)).toHaveLength(1);
    applyEvent(v, ++seq, { producerId: 'hub', body: 'agentForgotten', agentForgotten: { agentId: 'n1/agent-1' } } as never);
    expect(jobs(v)).toBeUndefined();
    start(v);
    change(v, {});
    applyEvent(v, ++seq, { producerId: 'hub', body: 'nodeForgotten', nodeForgotten: { nodeId: 'n1' } } as never);
    expect(v.nodes.get('n1')?.jobs).toBeUndefined();
  });

  it('is read from a snapshot', () => {
    const v = fromSnapshot({ nodes: [{ nodeId: 'n1', hostname: 'laptop', online: true, jobs: [wire(1), wire(2, { state: 3, exit: 1, endedMs: 9 }), wire(3, { state: 0 })] }] } as never);
    expect(jobs(v)?.map((j) => [j.id, j.state])).toEqual([[hexId(1), 'waiting'], [hexId(2), 'done']]);
  });

  it('keeps job.v1 among a long list of capabilities', () => {
    const names = [...Array.from({ length: 60 }, (_, i) => `x.${i}.v1`), 'job.v1'];
    const v = fromSnapshot({ nodes: [{ nodeId: 'n1', hostname: 'laptop', online: true, capabilities: { names } }] } as never);
    expect(machines(v)[0]!.capabilities).toContain('job.v1');
  });
});
