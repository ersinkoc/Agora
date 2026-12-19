// A machine's figures at a glance (ADR-0136): CPU busy, memory used and the one disk it names, as the icon bar's machine health reads
// them (shell/MachineHealth.tsx); and the right sidebar keeps its Usage tab while a machine is known.
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { DiskFigures, MachineFigures, MachineModel } from '../net/view';
import { glanceDisk, glanceOf } from './MachineGauges';
import { Details, Inspector } from './Inspector';

const GB = 1024 ** 3;
const NOW = 1_800_000_000_000;
const disk = (mount: string, total: number, free: number, workspaces = false): DiskFigures => ({ mount, total: total * GB, free: free * GB, data: true, workspaces });
const figures = (over: Partial<MachineFigures> = {}): MachineFigures => ({ cpuCount: 16, cpuBusy: 372, memTotal: 32 * GB, memAvailable: 19 * GB, workspaces: 0, atMs: NOW, disks: [disk('/', 512, 140, true)], ...over });
const machine = (id: string, online: boolean, f?: MachineFigures): MachineModel => ({ id, name: id, os: 'linux', online, agentsRunning: 0, lastSeenMs: NOW, ...(f ? { machine: f } : {}) });

describe('machines at a glance', () => {
  beforeEach(() => setLanguage('en'));

  it('works out CPU busy, memory used and the disk it names', () => {
    expect(glanceOf(figures())).toEqual({ cpu: 37, ram: 41, disk: { mount: '/', used: 73, free: 140 * GB, total: 512 * GB, level: 'ok' } });
    // A figure the node does not report is no figure, not zero.
    expect(glanceOf(figures({ cpuCount: 0, memTotal: 0, memAvailable: 0, disks: [] }))).toEqual({ cpu: undefined, ram: undefined, disk: undefined });
    // Busy at all is never 0 %, and nothing is over 100 %.
    expect(glanceOf(figures({ memAvailable: 32 * GB - 1, cpuBusy: 1000 }))).toMatchObject({ cpu: 100, ram: 1 });
  });

  it('names the disk that runs lowest, else the one with the workspaces, else the fullest', () => {
    expect(glanceDisk([disk('/', 500, 300, true), disk('/data', 100, 2)])?.mount).toBe('/data'); // critical beats an ok workspaces disk
    expect(glanceDisk([disk('/', 500, 300, true), disk('/data', 500, 100)])?.mount).toBe('/'); // both ok: the workspaces disk
    expect(glanceDisk([disk('/', 500, 300), disk('/data', 500, 100)])?.mount).toBe('/data'); // neither holds workspaces: the fullest
    expect(glanceDisk([])).toBeUndefined();
  });

  it('shows Usage in its detail and leaves it out of the rail even when a machine is known', () => {
    const rail = (machines?: MachineModel[]) => renderToStaticMarkup(<Inspector machines={machines} attention={[]} approvals={[]} changed={[]} boards={[]} messages={[]} projects={[]}
      onOpen={() => {}} onResolve={() => {}} open onOpenChange={() => {}} tab="usage" onTab={() => {}} />);
    const shown = rail([machine('laptop', true, figures())]);
    expect(shown).not.toContain('id="rail-usage"');
    const usage = renderToStaticMarkup(<Details machines={[machine('laptop', true, figures())]} attention={[]} approvals={[]} changed={[]} boards={[]} messages={[]} projects={[]} onOpen={() => {}} tab="usage" />);
    expect(usage).toContain('data-usage-all="side"'); // the tab draws All plans (t-10475); a machine's figures are Machines'
    // Neither usage nor a machine: no Usage tab, as before.
    expect(rail()).not.toContain('id="rail-usage"');
    expect(rail([])).not.toContain('id="rail-usage"');
  });
});
