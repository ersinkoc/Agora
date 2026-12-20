// @vitest-environment jsdom
// ADR-0197 (t-11669 step 2): the per-agent table of a machine: sorted by CPU, the sums, the rest of the machine, nothing without readings.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { MachineAgentUse } from './MachineAgentUse';
import type { AgentResourcesV } from '../net/agentResources';
import type { MachineFigures } from '../net/view';
import type { AgentTileModel } from '../model';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const GB = 1024 ** 3;
const MB = 1024 ** 2;
let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const use = (over: Partial<AgentResourcesV> = {}): AgentResourcesV => ({ cpuPermille: 120, memoryBytes: GB, memoryPeakBytes: GB, processes: 4, outliving: 0, children: [], atMs: 1, ...over });
const agent = (id: string, name: string, resources?: AgentResourcesV, closed = false) => ({ id, name, resources, closed }) as unknown as AgentTileModel;
const figures: MachineFigures = { cpuCount: 16, cpuBusy: 410, memTotal: 27 * GB, memAvailable: 13 * GB, disks: [], workspaces: 0, atMs: 1 };
const render = (agents: AgentTileModel[], opts: { figures?: MachineFigures; now?: number; open?: (id: string) => void } = {}) =>
  act(() => root.render(<MachineAgentUse agents={agents} figures={opts.figures} now={opts.now ?? 0} open={opts.open ?? (() => {})} />));
const names = () => [...host.querySelectorAll('tbody tr td:first-child .agent-use__agent')].map((c) => c.textContent);
const cells = (row: number) => [...host.querySelectorAll('tbody tr')[row]!.querySelectorAll('td')].map((c) => c.textContent);

describe('the machine\'s per-agent table', () => {
  const fleet = [agent('n/b', 'beta', use({ cpuPermille: 40, memoryBytes: 640 * MB })), agent('n/a', 'alpha', use({ cpuPermille: 120, outliving: 2 })), agent('n/c', 'gamma', use({ cpuPermille: 4, memoryBytes: 210 * MB, processes: 3 }))];

  it('draws nothing when no agent has a reading, or the agent is closed', () => {
    render([agent('n/x', 'x'), agent('n/y', 'y', use(), true)], { figures });
    expect(host.querySelector('[data-agent-use]')).toBeNull();
  });

  it('lists the agents by CPU, most first, with the figures in words', () => {
    render(fleet, { figures });
    expect(names()).toEqual(['alpha', 'beta', 'gamma']);
    expect(cells(0)[0]).toContain('alpha');
    expect(cells(0).slice(1)).toEqual(['12%', '1.0 GB', '4', '2']);
    expect(cells(2)[0]).toContain('gamma');
    expect(cells(2).slice(1)).toEqual(['<1%', '210 MB', '3', '']);
    expect(host.querySelector('tbody tr td:nth-child(2)')?.getAttribute('title')).toBe('12% of this machine\'s processor time, about 1.9 CPUs');
  });

  it('sums the agents and says the rest of the machine', () => {
    render(fleet, { figures });
    expect(host.querySelector('tfoot')?.textContent).toContain('These agents');
    expect(host.querySelector('tfoot')?.textContent).toContain('16%');
    expect(host.querySelector('.agent-use__rest')?.textContent).toBe('The rest of the machine: 25% CPU, 12 GB memory');
    render(fleet);
    expect(host.querySelector('.agent-use__rest')).toBeNull();
  });

  it('has no total for one agent', () => {
    render([fleet[0]!], { figures });
    expect(host.querySelector('tfoot')).toBeNull();
  });

  it('sorts again by memory or name when asked, with aria-sort on the sorted column', () => {
    render(fleet, { figures });
    expect([...host.querySelectorAll('th[aria-sort]')].map((h) => h.getAttribute('aria-sort'))).toEqual(['none', 'descending', 'none']);
    act(() => (host.querySelector('button[aria-label="Sort by Memory"]') as HTMLElement).click());
    expect(names()).toEqual(['alpha', 'beta', 'gamma']);
    act(() => (host.querySelector('button[aria-label="Sort by Agent"]') as HTMLElement).click());
    expect(host.querySelector('th[aria-sort="ascending"]')?.textContent).toBe('Agent');
    render([agent('n/z', 'zed', use({ cpuPermille: 900 })), ...fleet], { figures });
    expect(names()).toEqual(['alpha', 'beta', 'gamma', 'zed']);
  });

  it('keeps its order for 5 seconds while the figures move, then sorts again', () => {
    render([agent('n/a', 'alpha', use({ cpuPermille: 100 })), agent('n/b', 'beta', use({ cpuPermille: 50 }))], { now: 1000 });
    expect(names()).toEqual(['alpha', 'beta']);
    render([agent('n/a', 'alpha', use({ cpuPermille: 20 })), agent('n/b', 'beta', use({ cpuPermille: 500 }))], { now: 2000 });
    expect(names()).toEqual(['alpha', 'beta']);
    expect(cells(1)[1]).toBe('50%');
    render([agent('n/a', 'alpha', use({ cpuPermille: 20 })), agent('n/b', 'beta', use({ cpuPermille: 500 }))], { now: 6000 });
    expect(names()).toEqual(['beta', 'alpha']);
  });

  it('opens the agent from its name, the one link of a row', () => {
    const open = vi.fn();
    render(fleet, { figures, open });
    act(() => (host.querySelector('tbody tr td:first-child button') as HTMLElement).click());
    expect(open).toHaveBeenCalledWith('n/a');
    expect(host.querySelectorAll('tbody a').length).toBe(0);
  });

  it('links to the agent when given an address, as a machine page does', () => {
    act(() => root.render(<MachineAgentUse agents={fleet} figures={figures} now={0} href={(id) => `#/agent/${encodeURIComponent(id)}`} />));
    expect(host.querySelector('tbody tr td:first-child a')?.getAttribute('href')).toBe('#/agent/n%2Fa');
  });

  it('draws a reading older than a minute in italics with its age in words, for a screen reader too', () => {
    const old = [agent('n/a', 'alpha', use({ atMs: 1_000 })), agent('n/b', 'beta', use({ cpuPermille: 40, atMs: 119_000 }))];
    render(old, { figures, now: 125_000 });
    const rows = [...host.querySelectorAll('tbody tr')];
    expect(rows.map((r) => r.hasAttribute('data-stale'))).toEqual([true, false]);
    expect(rows[0]!.querySelector('td:nth-child(2)')?.textContent).toBe('12% (Read 2 min ago)');
    expect(rows[0]!.querySelector('td:nth-child(2)')?.getAttribute('title')).toContain('Read 2 min ago');
    expect(rows[1]!.querySelector('td:nth-child(2)')?.textContent).toBe('4%');
  });

  it('shows hidden or reordering characters of a name as escapes', () => {
    render([agent('n/a', 'al\u202Epha\u200B', use())], { figures });
    expect(names()).toEqual(['al\\u{202e}pha\\u{200b}']);
  });

  it('says it in Turkish too', () => {
    setLanguage('tr');
    render(fleet, { figures });
    expect(host.querySelector('h4')?.textContent).toBe('Bu makinedeki ajanlar');
    expect(cells(0)[1]).toBe('%12');
  });
});
