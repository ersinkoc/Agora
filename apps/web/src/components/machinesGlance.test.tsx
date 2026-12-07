// The Usage panel's glance at each machine (ADR-0136 figures): CPU, memory and one disk per row, a low or almost full disk said in words
// as well as in colour, an offline machine's last figures muted with when, and a machine without figures named only.
import { renderToStaticMarkup } from 'react-dom/server';
import { beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { DiskFigures, MachineFigures, MachineModel } from '../net/view';
import { glanceDisk, glanceOf, MachinesGlance } from './MachineGauges';
import { UsagePanel } from './UsagePanel';
import { Inspector } from './Inspector';

const GB = 1024 ** 3;
const NOW = 1_800_000_000_000;
const disk = (mount: string, total: number, free: number, workspaces = false): DiskFigures => ({ mount, total: total * GB, free: free * GB, data: true, workspaces });
const figures = (over: Partial<MachineFigures> = {}): MachineFigures => ({ cpuCount: 16, cpuBusy: 372, memTotal: 32 * GB, memAvailable: 19 * GB, workspaces: 0, atMs: NOW, disks: [disk('/', 512, 140, true)], ...over });
const machine = (id: string, online: boolean, f?: MachineFigures): MachineModel => ({ id, name: id, os: 'linux', online, agentsRunning: 0, lastSeenMs: NOW, ...(f ? { machine: f } : {}) });
const draw = (list: MachineModel[]) => renderToStaticMarkup(<MachinesGlance machines={list} now={NOW} />);
// One row's markup, by its machine id.
const row = (html: string, id: string) => html.slice(html.indexOf(`data-machine-glance="${id}"`), html.indexOf('</a>', html.indexOf(`data-machine-glance="${id}"`)));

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

  it('draws a row with each figure in words and a labelled bar, and opens the machine', () => {
    const html = draw([machine('laptop', true, figures())]);
    expect(html).toContain('<h3 class="panel-section-title">Machines</h3>');
    expect(html).toContain('href="#/machines/laptop"');
    // A figure never breaks between its number and its unit (white/agent-85: "57⏎%" in a narrow sidebar at 150 %).
    expect(html).toMatch(/CPU<\/span> <span class="whitespace-nowrap">37 %<\/span>/);
    expect(html).toMatch(/RAM<\/span> <span class="whitespace-nowrap">41 %<\/span>/);
    expect(html).toContain('140 GB free');
    expect(html).toContain('role="img" aria-label="CPU 37 % busy"');
    expect(html).toContain('role="img" aria-label="Memory 41 % used"');
    expect(html).toContain('role="img" aria-label="Disk / 73 % full"');
    expect(html).toContain('<span class="sr-only">Online</span>');
    expect(html).not.toMatch(/text-needs-you|text-danger|bar--low|bar--critical/);
  });

  it('says a low disk and an almost full one in words, in the needs-you and the danger colour', () => {
    const html = draw([machine('low', true, figures({ disks: [disk('/', 256, 20, true)] })), machine('full', true, figures({ disks: [disk('/', 80, 2.4, true)] }))]);
    const low = row(html, 'low');
    expect(low).toMatch(/<span class="text-needs-you">low · <span class="whitespace-nowrap">20 GB free<\/span><\/span>/);
    expect(low).toContain('machine-meter__bar machine-meter__bar--low" role="img" aria-label="Disk / 92 % full"');
    const full = row(html, 'full');
    expect(full).toMatch(/<span class="text-danger">almost full · <span class="whitespace-nowrap">2\.4 GB free<\/span><\/span>/);
    expect(full).toContain('machine-meter__bar--critical');
  });

  it('mutes an offline machine\'s last figures and says when they were measured; online machines come first', () => {
    const html = draw([machine('away', false, figures({ atMs: NOW - 2 * 3_600_000, disks: [disk('/', 80, 2.4, true)] })), machine('here', true, figures())]);
    expect(html.indexOf('data-machine-glance="here"')).toBeLessThan(html.indexOf('data-machine-glance="away"'));
    const away = row(html, 'away');
    expect(html).toContain('data-online="false" data-machine-glance="away"');
    expect(away).toMatch(/Offline · as of 2 hr\. ago/);
    // The words stay (colour is never the only sign) but the danger colour is the online machine's alone.
    expect(away).toContain('almost full · ');
    expect(away).not.toMatch(/text-danger|text-needs-you/);
  });

  it('names a machine without figures and draws no bars for it, for a single machine too', () => {
    const html = draw([machine('winpc', false)]);
    expect(html).toContain('Machines');
    expect(html).toContain('winpc');
    expect(html).toContain('No figures yet');
    expect(html).toContain('>Offline<');
    expect(html).not.toContain('role="img"');
    expect(draw([machine('new', true)])).not.toContain('Offline');
    expect(draw([])).toBe('');
  });

  it('leads the Usage panel, also before anything is measured', () => {
    const list = [machine('laptop', true, figures())];
    const empty = renderToStaticMarkup(<UsagePanel fleet={[]} now={NOW} machines={list} />);
    expect(empty).toContain('data-machines-glance');
    expect(empty.indexOf('No usage yet')).toBeGreaterThan(empty.indexOf('data-machines-glance'));
    const used = renderToStaticMarkup(<UsagePanel fleet={[{ id: 'laptop/a', name: 'claude · amber', accent: '#fff', machine: 'laptop', machineId: 'laptop', workspace: '/w', project: 'app', projectId: 'p', state: 'idle', preview: '', tokens: 5, startedMs: NOW - 1000 }]} now={NOW} machines={list} />);
    expect(used.indexOf('data-usage-totals')).toBeGreaterThan(used.indexOf('data-machines-glance'));
    expect(used.indexOf('data-machines-glance')).toBeGreaterThan(-1);
    expect(renderToStaticMarkup(<UsagePanel fleet={[]} now={NOW} />)).not.toContain('data-machines-glance');
  });

  it('keeps Usage in the rail whenever a machine is known, with the glance above the empty state', () => {
    const rail = (machines?: MachineModel[]) => renderToStaticMarkup(<Inspector machines={machines} attention={[]} approvals={[]} changed={[]} boards={[]} messages={[]} projects={[]}
      onOpen={() => {}} onResolve={() => {}} open onOpenChange={() => {}} tab="usage" onTab={() => {}} />);
    const shown = rail([machine('laptop', true, figures())]);
    expect(shown).toContain('id="rail-usage"');
    expect(shown.indexOf('No usage yet')).toBeGreaterThan(shown.indexOf('data-machines-glance'));
    expect(shown.indexOf('data-machines-glance')).toBeGreaterThan(-1);
    // Neither usage nor a machine: no Usage tab, as before.
    expect(rail()).not.toContain('id="rail-usage"');
    expect(rail([])).not.toContain('id="rail-usage"');
  });

  it('speaks Turkish', () => {
    setLanguage('tr');
    const html = draw([machine('m', true, figures({ disks: [disk('/', 256, 20, true)] })), machine('n', false)]);
    expect(html).toContain('Makineler');
    expect(html).toMatch(/Bellek<\/span> <span class="whitespace-nowrap">%41<\/span>/);
    expect(html).toContain('az kaldı · <span class="whitespace-nowrap">20 GB boş</span>');
    expect(html).toContain('Henüz ölçüm yok');
  });
});
