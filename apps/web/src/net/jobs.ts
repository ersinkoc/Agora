import { visible } from './hidden';
import { resourcesOf, type AgentResourcesV } from './agentResources';
import { num, type Num } from './view';

// ADR-0197 section 3 (t-12005, docs/ux/machine-jobs.md): the heavy jobs a machine runs for its agents, as its node reports them
// (`JobChanged`, the hub's `NodeSnapshot.jobs`). The window keeps them by the hub's own rules (`agora-hub` `projection/jobs.rs`): one entry per
// job id, every waiting and running job, the last `ENDED_KEPT` that ended; a job that ended never opens again. A job's command line and
// output are never here: the output's tail is read on request (`JobTailRead`).

export type JobClass = 'build' | 'test' | 'browser' | 'bench';
export type JobState = 'waiting' | 'running' | 'done' | 'ended' | 'cancelled';
export type JobWaitsFor = 'slot' | 'cpu' | 'memory' | 'exclusive';

export interface JobV {
  /** The node's 16 random bytes, as hex. */
  id: string;
  /** The node's own id of the agent (`agent-7`). */
  agentId: string;
  jobClass: JobClass;
  exclusive: boolean;
  state: JobState;
  /** While waiting: its place in the machine's line (1 is next) and why it waits. */
  position?: number;
  waitsFor?: JobWaitsFor;
  /** ms since the epoch; 0 until known. */
  submittedMs: number;
  startedMs: number;
  endedMs: number;
  /** Once done: its exit code, or minus the signal. */
  exit?: number;
  /** Once ended: its peak memory and CPU time (0: not read). */
  memoryPeakBytes: number;
  cpuMs: number;
  /** Why it did not finish by itself, a word of the node's (`agora-protocol` `JOB_REASONS`; the hub lets no other through). Only ever
   *  chooses between words of the window's own, never shown. */
  reason?: string;
  /** The most memory it may use; none when it has no cap or its node does not say. */
  memoryCapBytes?: number;
  /** What it uses while it runs (`job.resources.v1`). */
  use?: AgentResourcesV;
  /** The agent's few words on what it is; untrusted text, through `visible()`; empty when none. */
  note: string;
}

/** A machine whose node runs jobs (the owner's `jobs = on`) offers this. */
export const JOB_CAPABILITY = 'job.v1';

/** The hub's bounds: the ended jobs kept per machine, and a job id's length. */
export const ENDED_KEPT = 20;
const WAITING_KEPT = 64;
const WAITING_PER_AGENT = 4;
const ACTIVE_KEPT = 1024;
const ID_BYTES = 16;
const NOTE_MAX = 200;

const CLASSES: Record<number, JobClass> = { 1: 'build', 2: 'test', 3: 'browser', 4: 'bench' };
const STATES: Record<number, JobState> = { 1: 'waiting', 2: 'running', 3: 'done', 4: 'ended', 5: 'cancelled' };
const WAITS: Record<number, JobWaitsFor> = { 1: 'slot', 2: 'cpu', 3: 'memory', 4: 'exclusive' };

type Figures = Parameters<typeof resourcesOf>[0];
type Wire = {
  jobId?: Uint8Array | null; agentId?: string | null; jobClass?: number | null; exclusive?: boolean | null; state?: number | null;
  position?: number | null; waitsFor?: number | null; submittedMs?: Num; startedMs?: Num; endedMs?: Num; exit?: number | null;
  memoryPeakBytes?: Num; cpuMs?: Num; note?: string | null; reason?: string | null; memoryCapBytes?: Num; resources?: Figures;
};

const hex = (b: Uint8Array): string => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');

/** A job's id as the commands take it (`JobCancel`, `JobTailRead`), from the window's hex. */
export const jobIdBytes = (id: string): Uint8Array => Uint8Array.from(id.match(/../g) ?? [], (h) => parseInt(h, 16));

/** True while a job is waiting or running. */
export const activeJob = (j: Pick<JobV, 'state'>) => j.state === 'waiting' || j.state === 'running';

/** A job from the wire, or undefined for one the hub would not keep (a bad id, class or state, a note too long). */
export function jobOf(w: Wire | null | undefined): JobV | undefined {
  if (!w || !(w.jobId instanceof Uint8Array) || w.jobId.length !== ID_BYTES || !w.agentId) return undefined;
  const jobClass = CLASSES[w.jobClass ?? 0];
  const state = STATES[w.state ?? 0];
  const note = w.note ?? '';
  if (!jobClass || !state || new TextEncoder().encode(note).length > NOTE_MAX) return undefined;
  const waiting = state === 'waiting';
  const cap = num(w.memoryCapBytes);
  const use = state === 'running' ? resourcesOf(w.resources) : undefined;
  const waitsFor = waiting ? WAITS[w.waitsFor ?? 0] : undefined;
  return {
    id: hex(w.jobId), agentId: w.agentId, jobClass, exclusive: !!w.exclusive, state,
    ...(waiting && (w.position ?? 0) > 0 ? { position: w.position ?? 0 } : {}),
    ...(waitsFor ? { waitsFor } : {}),
    submittedMs: num(w.submittedMs), startedMs: num(w.startedMs), endedMs: num(w.endedMs),
    ...(state === 'done' ? { exit: w.exit ?? 0 } : {}),
    memoryPeakBytes: num(w.memoryPeakBytes), cpuMs: num(w.cpuMs),
    ...(state === 'ended' && w.reason ? { reason: w.reason } : {}),
    ...(cap > 0 ? { memoryCapBytes: cap } : {}),
    ...(use ? { use } : {}),
    note: visible(note),
  };
}

/** A machine's jobs after one change, by the hub's rules: a job that ended stays ended, a running one never waits again, and the
 *  oldest ended job leaves once more than `ENDED_KEPT` ended; at most 64 jobs wait, 4 of one agent. The list is new when it changed,
 *  the same one when the change was refused. */
export function withJob(list: readonly JobV[] | undefined, job: JobV): JobV[] | undefined {
  const jobs = [...(list ?? [])];
  if (job.state === 'waiting') {
    const waiting = jobs.filter((j) => j.id !== job.id && j.state === 'waiting');
    if (waiting.length >= WAITING_KEPT || waiting.filter((j) => j.agentId === job.agentId).length >= WAITING_PER_AGENT) return list as JobV[] | undefined;
  }
  const i = jobs.findIndex((j) => j.id === job.id);
  const old = jobs[i];
  if (old) {
    if (old.agentId !== job.agentId || !activeJob(old) || (old.state === 'running' && job.state === 'waiting')) return list as JobV[] | undefined;
    jobs.splice(i, 1);
    // Only the figures' own event brings them: the job said again keeps the last, its end drops them.
    if (job.state === 'running' && old.use) job = { use: old.use, ...job };
  } else if (activeJob(job) && jobs.filter(activeJob).length >= ACTIVE_KEPT) return list as JobV[] | undefined;
  jobs.push(job);
  const ended = jobs.filter((j) => !activeJob(j));
  if (ended.length > ENDED_KEPT) {
    const oldest = ended.reduce((a, b) => (b.endedMs < a.endedMs ? b : a));
    jobs.splice(jobs.indexOf(oldest), 1);
  }
  return jobs;
}

/** A machine's jobs after a reading of one (`JobResources`): a running job of that agent only. */
export function withFigures(list: readonly JobV[] | undefined, w: Figures & { jobId?: Uint8Array | null; agentId?: string | null }): JobV[] | undefined {
  const use = resourcesOf(w);
  const id = hex(w.jobId ?? new Uint8Array());
  return use && list?.map((j) => (j.id === id && j.agentId === w.agentId && j.state === 'running' ? { ...j, use } : j)) || list as JobV[] | undefined;
}

/** A machine's jobs as the window shows them: running first (longest running first), then waiting by place in line, then ended,
 *  newest first; the id breaks ties so rows never swap between changes. */
export function jobsInOrder(list: readonly JobV[]): { running: JobV[]; waiting: JobV[]; ended: JobV[] } {
  const byId = (a: JobV, b: JobV) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
  return {
    running: list.filter((j) => j.state === 'running').sort((a, b) => a.startedMs - b.startedMs || byId(a, b)),
    waiting: list.filter((j) => j.state === 'waiting').sort((a, b) => (a.position ?? Infinity) - (b.position ?? Infinity) || a.submittedMs - b.submittedMs || byId(a, b)),
    ended: list.filter((j) => !activeJob(j)).sort((a, b) => b.endedMs - a.endedMs || byId(a, b)),
  };
}
