// @vitest-environment jsdom
// ADR-0197 section 3 (t-12005, docs/ux/machine-jobs.md): a machine's Jobs, the output of a job, the owner's cancel, and the agent breakdown's
// jobs line.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { JobV } from '../net/jobs';
import type { AgentResourcesV } from '../net/agentResources';
import { AgentUseFigure } from './AgentUse';
import { JobActionsContext, jobStateWords, MachineJobs, type JobActions } from './MachineJobs';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const NOW = 1_800_000_000_000;
const MIN = 60_000;
let n = 0;
const job = (over: Partial<JobV>): JobV => ({ id: (++n).toString(16).padStart(32, '0'), agentId: 'agent-7', jobClass: 'build', exclusive: false, state: 'waiting',
  submittedMs: NOW - 10 * MIN, startedMs: 0, endedMs: 0, memoryPeakBytes: 0, cpuMs: 0, note: 'cargo test -p agora-node', ...over });
const machine = (jobs: JobV[], capabilities = ['job.v1'], online = true) => ({ id: 'n1', online, capabilities, jobs });
const agent = (id: string) => (id === 'agent-7' ? { name: 'fixer', href: '#/agent/n1%2Fagent-7' } : undefined);
const show = (m: ReturnType<typeof machine>, actions: JobActions = {}, empty = false) =>
  act(() => root.render(<JobActionsContext.Provider value={actions}><MachineJobs m={m} now={NOW} agent={agent} empty={empty} /></JobActionsContext.Provider>));
const rows = () => [...host.querySelectorAll<HTMLElement>('[data-job]')];
const rowText = (i: number) => rows()[i]?.querySelector('.machine-jobs__state')?.textContent;
const click = (el: Element | null | undefined) => act(() => { (el as HTMLElement).click(); });
/** Opens the ended jobs (remembered per machine for the page's life, so a test may find them open). */
const openEnded = () => { const b = host.querySelector<HTMLButtonElement>('[data-machine-jobs-ended]'); if (b?.getAttribute('aria-expanded') === 'false') click(b); };
const settle = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });

describe("a machine's Jobs", () => {
  it('draws nothing where the node does not offer job.v1, or the machine is offline', () => {
    show(machine([job({})], []));
    expect(host.textContent).toBe('');
    show(machine([job({})], ['job.v1'], false));
    expect(host.textContent).toBe('');
  });

  it('says "No jobs right now" on a machine\'s page only', () => {
    show(machine([]));
    expect(host.textContent).toBe('');
    show(machine([]), {}, true);
    expect(host.textContent).toContain('No jobs right now');
  });

  it('lists running first, then waiting by place in line, with the words of each state, and folds the ended ones', () => {
    show(machine([
      job({ state: 'waiting', position: 2, waitsFor: 'slot', jobClass: 'browser' }),
      job({ state: 'running', startedMs: NOW - 3 * MIN }),
      job({ state: 'waiting', position: 1, waitsFor: 'memory', jobClass: 'test' }),
      job({ state: 'done', exit: 101, startedMs: NOW - 12 * MIN, endedMs: NOW - 10 * MIN, memoryPeakBytes: 2 ** 30, cpuMs: 90_000 }),
    ]));
    expect(host.querySelector('.machine-jobs__head')?.textContent).toBe('Jobs1 running · 2 waiting');
    expect(rows().map((r) => r.dataset.jobState)).toEqual(['running', 'waiting', 'waiting']);
    expect(rowText(0)).toBe('Running · 3 min');
    expect(jobStateWords(job({ state: 'running', startedMs: NOW - 59_000 }), NOW).words).toBe('Running · just now');
    expect(rowText(1)).toBe('Next · Waiting for memory');
    expect(rowText(2)).toBe('1 ahead · Waiting for its turn');
    expect(rows()[0]?.textContent).toContain('Build');
    expect(rows()[0]?.querySelector('a')?.getAttribute('href')).toBe('#/agent/n1%2Fagent-7');
    expect(rows()[0]?.querySelector('bdi')?.textContent).toBe('cargo test -p agora-node');
    const fold = host.querySelector<HTMLButtonElement>('[data-machine-jobs-ended]')!;
    expect(fold.querySelector('.kit-group__label')?.textContent).toBe('Ended');
    expect(fold.querySelector('.kit-count')?.textContent).toBe('1');
    expect(fold.getAttribute('aria-expanded')).toBe('false');
    click(fold);
    expect(fold.getAttribute('aria-expanded')).toBe('true');
    expect(rowText(3)).toBe('Failed (exit 101) · 2 min · 1.0 GB · 10 min ago');
    expect(rows()[3]?.querySelector('.kit-mark.kit-tone-danger')).not.toBeNull();
    expect(rows()[3]?.title).toBe('1 min 30 s of processor time');
    // Remembered for this machine: drawn again, it is still open.
    act(() => root.unmount()); root = createRoot(host);
    show(machine([job({ state: 'done', exit: 0, endedMs: NOW })]));
    expect(host.querySelector('[data-machine-jobs-ended]')?.getAttribute('aria-expanded')).toBe('true');
  });

  it('says how each ended job ended, never a pass for one that did not finish, and names an agent that has left by its id', () => {
    show(machine([
      job({ state: 'done', exit: 0, endedMs: NOW - 1 }), job({ state: 'done', exit: -9, endedMs: NOW - 2 }),
      job({ state: 'ended', endedMs: NOW - 3, agentId: 'agent-gone' }), job({ state: 'cancelled', endedMs: NOW - 4, exclusive: true }),
    ]));
    openEnded();
    expect(rows().map((r) => r.querySelector('.machine-jobs__state')?.textContent?.split(' · ')[0])).toEqual(['Finished', 'Stopped by signal 9', 'Did not finish', 'Cancelled']);
    expect(rows()[1]?.querySelector('.machine-jobs__state')?.getAttribute('title')).toBe('It was killed.');
    // Only a failed exit code is the cross; one that did not finish, a signal and a cancel are the neutral dashed ring.
    const crosses = rows().map((r) => !!r.querySelector('.kit-mark.kit-tone-danger'));
    expect(crosses).toEqual([false, false, false, false]);
    expect(rows()[2]?.querySelector('.machine-jobs__state')?.getAttribute('title')).toMatch(/^Ended before it finished/);
    expect(rows()[2]?.querySelector('.machine-jobs__agent')?.tagName).toBe('SPAN');
    expect(rows()[2]?.querySelector('.machine-jobs__agent')?.textContent).toBe('agent-gone');
    expect(rows()[3]?.textContent).toContain('Runs alone');
  });

  it('says why a job did not finish, and only words of its own (t-13310)', () => {
    const words = (reason?: string) => jobStateWords(job({ state: 'ended', reason }), NOW);
    expect(['time_limit', 'memory_cap', 'node_restart', 'agent_gone', 'not_started_checkout', 'not_started_confinement', 'not_started_start', 'memory_cap_not_set'].map((r) => words(r))).toEqual([
      'Stopped at its time limit', 'Stopped at its memory cap', 'Stopped when Agora restarted', 'Stopped with its agent', 'Not started: its folder could not be used',
      'Not started: it could not be confined', 'Not started: its command could not run', 'Stopped: its memory cap could not be set'].map((w) => ({ words: w })));
    for (const r of [undefined, '', '<b>new</b>', 'other']) expect(words(r)).toMatchObject({ words: 'Did not finish', title: expect.stringMatching(/^Ended before it finished/) });
  });

  it('says what a running job uses now, and its memory cap (t-12005)', () => {
    const use = { cpuPermille: 254, memoryBytes: 1.2 * 2 ** 30, memoryPeakBytes: 2 ** 31, processes: 0, outliving: 0, children: [], atMs: NOW - 5000 };
    const running = (over: Partial<JobV>) => { show(machine([job({ state: 'running', startedMs: NOW - 3 * MIN, ...over })])); return rowText(0); };
    expect(running({ use })).toBe('Running · 3 min · 25% CPU · 1.2 GB');
    expect(running({ use, memoryCapBytes: 8 * 2 ** 30 })).toBe('Running · 3 min · 25% CPU · 1.2 GB of 8.0 GB');
    expect(running({ use: { ...use, cpuPermille: 0 } })).toBe('Running · 3 min · 1.2 GB'); // macOS measures no CPU: not "0%"
    expect(running({ use: { ...use, atMs: NOW - 5 * MIN } })).toBe('Running · 3 min');
    show(machine([job({ state: 'ended', reason: 'memory_cap', startedMs: NOW - 9 * MIN, endedMs: NOW - 2 * MIN, memoryPeakBytes: 8 * 2 ** 30, memoryCapBytes: 8 * 2 ** 30 })]));
    openEnded();
    expect(rowText(0)).toBe('Stopped at its memory cap · 7 min · 8.0 GB of 8.0 GB · 2 min ago');
  });

  it('says why an exclusive job waits, from its side and from the others\'', () => {
    show(machine([job({ position: 1, waitsFor: 'exclusive', exclusive: true }), job({ position: 2, waitsFor: 'exclusive' })]));
    expect(rowText(0)).toBe('Next · Waiting to run alone');
    expect(rowText(1)).toBe('1 ahead · Waiting for a job that runs alone');
  });
});

describe("a job's Cancel", () => {
  it('is offered only to the owner, on a waiting or running job, and asks once more before it cancels', async () => {
    const jobs = [job({ state: 'running', startedMs: NOW - MIN }), job({ state: 'done', exit: 0, endedMs: NOW })];
    show(machine(jobs), { tail: vi.fn() });
    expect(host.querySelector('[data-job-cancel]')).toBeNull();
    const cancel = vi.fn(async () => {});
    show(machine(jobs), { cancel });
    expect(host.querySelectorAll('[data-job-cancel]')).toHaveLength(1);
    expect(host.querySelector('[data-job-cancel]')?.getAttribute('aria-label')).toBe('Cancel the job: Build, fixer');
    click(host.querySelector('[data-job-cancel]'));
    expect(rows()[0]?.textContent).toContain('Cancel this job?');
    expect(document.activeElement?.textContent).toBe('Keep it');
    click(document.activeElement);
    expect(cancel).not.toHaveBeenCalled();
    expect(document.activeElement?.hasAttribute('data-job-cancel')).toBe(true);
    click(host.querySelector('[data-job-cancel]'));
    act(() => { document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    expect(document.activeElement?.hasAttribute('data-job-cancel')).toBe(true);
    click(host.querySelector('[data-job-cancel]'));
    click(host.querySelector('[data-job-cancel-go]'));
    await settle();
    expect(cancel).toHaveBeenCalledWith('n1', jobs[0]!.id);
    // The row changes only when the machine says so: it is still running here.
    expect(rows()[0]?.dataset.jobState).toBe('running');
  });

  it('says a refusal in the row', async () => {
    show(machine([job({})]), { cancel: vi.fn(async () => { throw { code: 'job.unknown' }; }) });
    click(host.querySelector('[data-job-cancel]'));
    click(host.querySelector('[data-job-cancel-go]'));
    await settle();
    expect(host.querySelector('[role=alert]')?.textContent).toBe('This job has already ended.');
    show(machine([job({})]), { cancel: vi.fn(async () => { throw { code: 'zz.unknown' }; }) });
    click(host.querySelector('[data-job-cancel]'));
    click(host.querySelector('[data-job-cancel-go]'));
    await settle();
    expect(host.querySelector('[role=alert]')?.textContent).toBe('Could not cancel the job.');
  });
});

describe("a job's Output", () => {
  const panel = () => document.querySelector<HTMLElement>('[data-job-output-panel]');

  it('is offered only once a job ended (the node keeps its tail from then), and only with a way to read it', () => {
    show(machine([job({}), job({ state: 'running', startedMs: NOW })]), { tail: vi.fn() });
    expect(host.querySelector('[data-job-output]')).toBeNull();
    show(machine([job({ state: 'done', exit: 0, endedMs: NOW })]));
    openEnded();
    expect(host.querySelector('[data-job-output]')).toBeNull();
  });

  it('reads the tail once when opened, as text, and says when older output was cut', async () => {
    const tail = vi.fn(async () => ({ tail: 'line 1\n<b>error</b>\u202E', cut: true }));
    const j = job({ state: 'done', exit: 1, startedMs: NOW - MIN, endedMs: NOW, jobClass: 'test' });
    show(machine([j]), { tail });
    openEnded();
    click(host.querySelector('[data-job-output]'));
    await settle();
    expect(tail).toHaveBeenCalledWith('n1', j.id);
    expect(panel()?.getAttribute('aria-label')).toBe("fixer's test · output");
    const pre = panel()?.querySelector('pre');
    expect(pre?.textContent).toContain('<b>error</b>');
    expect(pre?.querySelector('b')).toBeNull();
    expect(pre?.textContent).not.toContain('\u202E');
    expect(panel()?.textContent).toContain('Older output is not shown.');
    expect(tail).toHaveBeenCalledTimes(1);
  });

  it('says a refusal', async () => {
    show(machine([job({ state: 'done', exit: 0, endedMs: NOW })]), { tail: vi.fn(async () => { throw { code: 'auth.forbidden' }; }) });
    openEnded();
    click(host.querySelector('[data-job-output]'));
    await settle();
    expect(panel()?.querySelector('[role=alert]')?.textContent).toMatch(/^Only the machine's owner/);
  });

  it('ignores a stale tail response after close and reopen (F517120)', async () => {
    const reqs: Array<{ resolve: (v: { tail: string; cut: boolean }) => void }> = [];
    const tail = vi.fn(() => new Promise<{ tail: string; cut: boolean }>((resolve) => { reqs.push({ resolve }); }));
    show(machine([job({ state: 'done', exit: 0, endedMs: NOW })]), { tail });
    openEnded();
    const btn = host.querySelector('[data-job-output]');
    click(btn);
    click(btn);
    click(btn);
    reqs[1]!.resolve({ tail: 'NEW_OUTPUT', cut: false });
    await settle();
    reqs[0]!.resolve({ tail: 'OLD_OUTPUT', cut: false });
    await settle();
    expect(panel()?.textContent).toContain('NEW_OUTPUT');
    expect(panel()?.textContent).not.toContain('OLD_OUTPUT');
  });
});

describe("the agent breakdown's jobs line", () => {
  const reading: AgentResourcesV = { cpuPermille: 120, memoryBytes: 2 ** 30, memoryPeakBytes: 2 ** 30, processes: 4, outliving: 0, children: [], atMs: NOW - 1000 };
  const open = (jobs?: { running: number; waiting: number; machineId?: string; machine?: string }) => {
    act(() => root.render(<AgentUseFigure name="fixer" resources={reading} cpuCount={8} now={NOW} jobs={jobs} />));
    click(host.querySelector('[data-agent-use-figure]'));
    return document.querySelector<HTMLElement>('[data-agent-use-jobs]');
  };

  it('says its running and waiting jobs, that the figures above leave them out, and links to its machine', () => {
    const line = open({ running: 1, waiting: 2, machineId: 'n1', machine: 'laptop' });
    expect(line?.querySelector('span')?.textContent).toBe('1 running · 2 waiting, not counted above');
    expect(line?.querySelector('span')?.title).toMatch(/figures above leave them out/);
    const link = line?.querySelector('a');
    expect(link?.getAttribute('href')).toBe('#/machines/n1');
    expect(link?.textContent).toBe('On laptop →');
    expect(link?.querySelector('bdi')?.textContent).toBe('laptop');
    // Following it closes the breakdown before the window moves.
    act(() => { link?.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true })); });
    expect(document.querySelector('[data-agent-use-breakdown]')).toBeNull();
  });

  it('draws nothing without a job', () => {
    expect(open(undefined)).toBeNull();
  });
});
