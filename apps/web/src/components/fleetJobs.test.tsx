// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { JobV } from '../net/jobs';
import type { MachineModel } from '../net/view';
import { JobActionsContext, type JobActions } from './jobActions';
import { FleetJobs } from './FleetJobs';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement, root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const NOW = 1_800_000_000_000;
const job = (over: Partial<JobV> = {}): JobV => ({ id: '1'.repeat(32), agentId: 'agent-1', jobClass: 'test', exclusive: false, state: 'running', submittedMs: NOW - 4 * 60_000, startedMs: NOW - 3 * 60_000, endedMs: 0, memoryPeakBytes: 0, cpuMs: 0, note: 'tests', ...over });
const machine = (id: string, jobs: JobV[], over: Partial<MachineModel> = {}): MachineModel => ({ id, name: id, os: 'linux', online: true, agentsRunning: 1, capabilities: ['job.v1'], lastSeenMs: NOW - 2 * 60_000, jobs, ...over });
const agent = (node: string): AgentTileModel => ({ id: `${node}/agent-1`, name: `${node} agent`, machineId: node, machine: node, workspace: 'folder', project: `${node} project`, projectId: `${node}-project`, state: 'working', preview: '', accent: 'var(--agent-slate)' });
const draw = (machines: MachineModel[], actions: JobActions = {}, live = true, now = NOW) => act(() => root.render(
  <JobActionsContext.Provider value={actions}><FleetJobs machines={machines} agents={machines.map(m => agent(m.id))} now={now} live={live} /></JobActionsContext.Provider>));
const click = (element: Element | null) => act(() => (element as HTMLElement).click());
const row = (node: string) => host.querySelector(`[data-job-machine="${node}"]`)!.closest<HTMLLIElement>('[data-job]')!;
const settle = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });

it('keeps equal job and agent IDs on different machines bound to their own actions and links', async () => {
  const alpha = machine('alpha', [job()]), beta = machine('beta', [job()]);
  const calls: string[][] = [];
  const actions: JobActions = { cancel: async (node, id) => { calls.push([node, id]); } };
  draw([alpha, beta], actions);
  expect(row('alpha').querySelector('.machine-jobs__agent')?.getAttribute('href')).toBe('#/agent/alpha%2Fagent-1');
  expect(row('beta').querySelector('.machine-jobs__agent')?.getAttribute('href')).toBe('#/agent/beta%2Fagent-1');
  click(row('beta').querySelector('[data-job-cancel]'));
  expect(document.activeElement?.textContent).toBe('Keep it');
  draw([{ ...beta, name: 'A before alpha' }, alpha], actions);
  expect(row('beta').querySelector('[role=alertdialog]')).not.toBeNull();
  expect(row('alpha').querySelector('[role=alertdialog]')).toBeNull();
  click(row('beta').querySelector('[data-job-cancel-go]')); await settle();
  expect(calls).toEqual([['beta', '1'.repeat(32)]]);
});

it('retains the received running state with a frozen clock and disabled actions when the window disconnects', () => {
  const calls: string[] = [], m = machine('alpha', [job()]);
  const actions: JobActions = { cancel: async node => { calls.push(node); } };
  draw([m], actions, false);
  const received = row('alpha').querySelector('.machine-jobs__state')?.textContent;
  expect(row('alpha').dataset.jobState).toBe('running');
  expect(row('alpha').querySelector<HTMLButtonElement>('[data-job-cancel]')?.disabled).toBe(true);
  draw([m], actions, false, NOW + 60_000);
  expect(row('alpha').querySelector('.machine-jobs__state')?.textContent).toBe(received);
  click(row('alpha').querySelector('[data-job-cancel]'));
  expect(calls).toEqual([]);
  expect(host.textContent).toContain('Jobs may still be running');
});

it('uses window navigation for a normal machine press and keeps modified link presses native', () => {
  const opened: string[] = [];
  act(() => root.render(<FleetJobs machines={[machine('alpha', [job()])]} agents={[agent('alpha')]} now={NOW} live onOpenMachine={id => opened.push(id)} />));
  const link = row('alpha').querySelector<HTMLAnchorElement>('[data-job-machine] > a')!;
  const normal = new MouseEvent('click', { bubbles: true, cancelable: true, button: 0 });
  act(() => { link.dispatchEvent(normal); });
  expect(opened).toEqual(['alpha']); expect(normal.defaultPrevented).toBe(true);
  for (const flags of [{ ctrlKey: true }, { metaKey: true }, { shiftKey: true }, { altKey: true }, { button: 1 }]) {
    const modified = new MouseEvent('click', { bubbles: true, cancelable: true, button: 0, ...flags });
    act(() => { link.dispatchEvent(modified); });
    expect(modified.defaultPrevented).toBe(false);
  }
  expect(opened).toEqual(['alpha']);
});

it('keeps held jobs visible if a machine goes offline or no longer advertises job actions', () => {
  draw([machine('alpha', [job()], { online: false, capabilities: [] })], { cancel: async () => {} });
  expect(row('alpha').dataset.jobState).toBe('running');
  expect(row('alpha').querySelector<HTMLButtonElement>('[data-job-cancel]')?.disabled).toBe(true);
  expect(row('alpha').textContent).toContain('Last received');
});

it('keeps ended folded and reads the selected machine output as text with the original output component', async () => {
  const calls: string[][] = [];
  draw([machine('alpha', [job({ state: 'done', exit: 0, endedMs: NOW - 10_000 })]), machine('beta', [job({ state: 'done', exit: 3, endedMs: NOW - 20_000 })])], {
    tail: async (node, id) => { calls.push([node, id]); return { tail: '<script>program text</script>', cut: false }; },
  });
  expect(host.querySelector('[data-job]')).toBeNull();
  click(host.querySelector('[data-fleet-jobs-ended]'));
  click(row('beta').querySelector('[data-job-output]')); await settle();
  expect(calls).toEqual([['beta', '1'.repeat(32)]]);
  expect(document.querySelector('[data-job-output-panel] pre')?.textContent).toBe('<script>program text</script>');
  expect(document.querySelector('[data-job-output-panel] script')).toBeNull();
});
