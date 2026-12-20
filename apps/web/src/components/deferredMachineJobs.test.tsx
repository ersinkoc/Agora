// @vitest-environment jsdom
// t-12050: a machine's Jobs is a chunk of its own. Where it is not drawn it is not loaded; where it is drawn before it is in, its place is
// kept; once preloaded it is drawn at once, never through a loading step.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { JobV } from '../net/jobs';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { vi.resetModules(); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.doUnmock('./MachineJobs'); });

const NOW = 1_800_000_000_000;
const job = (state: JobV['state']): JobV => ({ id: '1'.padStart(32, '0'), agentId: 'agent-7', jobClass: 'build', exclusive: false, state,
  submittedMs: NOW - 60_000, startedMs: state === 'running' ? NOW - 60_000 : 0, endedMs: 0, memoryPeakBytes: 0, cpuMs: 0, note: 'cargo build' });
const machine = (jobs: JobV[], capabilities = ['job.v1']) => ({ id: 'n1', online: true, capabilities, jobs });
const agent = () => undefined;

describe("a machine's Jobs, loaded on its own", () => {
  it('neither draws nor loads where the node offers no jobs, or a machine has none and is not its own page', async () => {
    const load = vi.fn();
    vi.doMock('./MachineJobs', () => { load(); return { MachineJobs: () => <p>jobs</p> }; });
    const { MachineJobs } = await import('./DeferredMachineJobs');
    act(() => root.render(<><MachineJobs m={machine([job('running')], [])} now={NOW} agent={agent} /><MachineJobs m={machine([])} now={NOW} agent={agent} /></>));
    await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
    expect(host.textContent).toBe('');
    expect(load).not.toHaveBeenCalled();
  });

  it('keeps its place (the head and a row each) while it loads, then draws it', async () => {
    let arrive = () => {};
    const arrived = new Promise<void>((r) => { arrive = r; });
    vi.doMock('./MachineJobs', async () => { await arrived; return { MachineJobs: () => <p data-real="">jobs</p> }; });
    const { MachineJobs } = await import('./DeferredMachineJobs');
    act(() => root.render(<MachineJobs m={machine([job('running'), job('waiting')])} now={NOW} agent={agent} />));
    const kept = host.querySelector('[data-machine-jobs-loading]');
    expect(kept?.textContent).toBe('Jobs');
    expect((kept?.lastElementChild as HTMLElement).style.minHeight).toBe('calc(2 * var(--machine-jobs-row, 2.75rem))');
    await act(async () => { arrive(); await arrived; await new Promise((r) => setTimeout(r, 10)); });
    expect(host.querySelector('[data-real]')).not.toBeNull();
    expect(host.querySelector('[data-machine-jobs-loading]')).toBeNull();
  });

  it('once preloaded, is drawn in the first render, with no loading step', async () => {
    vi.doMock('./MachineJobs', () => ({ MachineJobs: () => <p data-real="">jobs</p> }));
    const { MachineJobs, preloadMachineJobs } = await import('./DeferredMachineJobs');
    preloadMachineJobs();
    await act(async () => { await new Promise((r) => setTimeout(r, 10)); });
    act(() => root.render(<MachineJobs m={machine([job('running')])} now={NOW} agent={agent} />));
    expect(host.querySelector('[data-real]')).not.toBeNull();
    expect(host.querySelector('[data-machine-jobs-loading]')).toBeNull();
  });
});
