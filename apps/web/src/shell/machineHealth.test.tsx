// @vitest-environment jsdom
// #1280: the icon bar's machine health. A ring above the bar's foot says every machine's health in colour and in words; a
// click shows it in the second area, grouped, while the main area stays as it was; any place, or folding the area, gives it back.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import type { PlaceId, PlaceProps } from './place';

// Every draw of the ring asks for its short name once; counting those asks counts its draws.
const ringDraws = vi.hoisted(() => ({ n: 0 }));
vi.mock('../i18n', async (load) => {
  const real = await load<typeof import('../i18n')>();
  return { ...real, t: (key: string, args?: Record<string, unknown>) => { if (key === 'machine-health-short') ringDraws.n += 1; return real.t(key, args as never); } };
});
const { setLanguage } = await import('../i18n');
const { PLACES } = await import('./places');
const { Shell } = await import('./Shell');

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); localStorage.clear(); ringDraws.n = 0; host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const machines = demoMachines as MachineModel[];
const draw = (opts: { place?: PlaceId; side?: boolean; onSide?: (open: boolean) => void; go?: (place: PlaceId, item?: string) => void; list?: MachineModel[]; fleet?: PanelState['fleet']; link?: PanelState['link'] } = {}) => {
  const state: PanelState = { fleet: opts.fleet ?? demoAgents, machines: opts.list ?? machines, approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: opts.link ?? 'live' };
  const props: PlaceProps = { state, sources: {}, actions: { openAgent: () => {} } as unknown as HostActions,
    nav: { place: opts.place ?? 'agents', item: undefined, go: opts.go ?? (() => {}) },
    host: { workspace: () => <p data-work="">work</p>, panel: () => null, agentList: () => <p data-agent-list="">agents</p> } };
  act(() => root.render(<Shell places={PLACES} props={props} start={null} end={null} side={opts.side ?? true} onSide={opts.onSide ?? (() => {})} />));
};
const ring = () => host.querySelector<HTMLButtonElement>('.machine-health')!;
const side = () => host.querySelector('[data-machine-health-side]');

describe('the icon bar\'s machine health', () => {
  it('sits above the bar\'s foot and says the worst in words, not only in colour', () => {
    draw();
    const foot = [...host.querySelectorAll('.shell-bar > button')].slice(-2);
    expect(foot[0]).toBe(ring());
    expect(foot[1]?.textContent).toContain('Settings');
    expect(ring().dataset.health).toBe('critical');
    expect(ring().getAttribute('aria-label')).toBe('Machine health: Build server: Disk / is almost full, 2.4 GB free, and 1 more');
    expect(ring().title).toBe(ring().getAttribute('aria-label'));
  });

  it('is not there without machines', () => {
    draw({ list: [] });
    expect(host.querySelector('.machine-health')).toBeNull();
  });

  it('shows every machine in the second area, grouped, and leaves the main area as it was', () => {
    draw();
    const main = host.querySelector('main')!;
    act(() => ring().click());
    expect(ring().getAttribute('aria-pressed')).toBe('true');
    expect(host.querySelector('main')).toBe(main);
    expect(main.dataset.place).toBe('agents');
    expect(host.querySelector('[data-agent-list]')?.closest<HTMLElement>('.shell-side')?.hidden).toBe(true);
    const groups = [...side()!.querySelectorAll<HTMLElement>('[data-health-group]')].map((g) => g.dataset.healthGroup);
    expect(groups).toEqual(['attention', 'fine', 'offline']);
    const attention = side()!.querySelector('[data-health-group="attention"]')!;
    expect(attention.querySelector('[data-machine-health-row]')?.textContent).toContain('Disk / is almost full');
    // Offline machines start folded: their figures are their last ones.
    expect(side()!.querySelector('[data-health-group="offline"] [data-machine-health-row]')).toBeNull();
    expect(host.querySelector('.shell-side')?.getAttribute('aria-label')).toBe('Machine health');
  });

  it('keeps machines with no figures out of Fine even when none have reported', () => {
    draw({ list: [{ ...machines[0]!, online: true, machine: undefined }] });
    act(() => ring().click());
    expect(ring().dataset.health).toBe('none');
    expect(side()!.querySelector('[data-health-group="fine"]')).toBeNull();
    expect(side()!.querySelector('[data-health-group="missing"]')?.textContent).toContain('No figures yet');
  });

  it('separates missing figures from healthy readings and updates the summary when they arrive', () => {
    const m = machines.find((m) => m.online && m.machine)!;
    const fine = { ...m, machine: { ...m.machine!, disks: [], memAvailable: m.machine!.memTotal, cpuBusy: 0 } };
    const other = { ...fine, id: 'other', name: 'Other' };
    draw({ list: [fine, { ...other, machine: undefined }] });
    act(() => ring().click());
    expect(ring().title).toContain('Some online machines have no figures yet');
    expect(side()!.querySelector('[data-health-group="fine"] [data-machine-health-row="other"]')).toBeNull();
    expect(side()!.querySelector('[data-health-group="missing"] [data-machine-health-row="other"]')).toBeTruthy();
    draw({ list: [fine, other] });
    expect(side()!.querySelector('[data-health-group="missing"]')).toBeNull();
    expect(ring().title).toContain('All online machines are fine');
  });

  it('opens a machine, or Machines, from the area', () => {
    const go = vi.fn();
    draw({ go });
    act(() => ring().click());
    act(() => side()!.querySelector<HTMLButtonElement>('[data-machine-health-row]')!.click());
    expect(go).toHaveBeenLastCalledWith('machines', expect.any(String));
    act(() => host.querySelector<HTMLButtonElement>('[data-machine-health-open]')!.click());
    expect(go).toHaveBeenLastCalledWith('machines', undefined);
  });

  it('gives the area back on a second click or on the current place\'s icon, without folding it', () => {
    const onSide = vi.fn();
    draw({ onSide });
    act(() => ring().click());
    act(() => ring().click());
    expect(side()).toBeNull();
    expect(host.querySelector('[data-agent-list]')?.closest<HTMLElement>('.shell-side')?.hidden).toBe(false);
    act(() => ring().click());
    act(() => host.querySelector<HTMLButtonElement>('.shell-place[aria-current="page"]')!.click());
    expect(side()).toBeNull();
    expect(onSide).not.toHaveBeenCalled();
  });

  it('opens a folded area, and a folded area forgets it', () => {
    const onSide = vi.fn();
    draw({ side: false, onSide });
    act(() => ring().click());
    expect(onSide).toHaveBeenCalledWith(true);
    draw({ side: true, onSide });
    expect(side()).not.toBeNull();
    draw({ side: false, onSide });
    draw({ side: true, onSide });
    expect(side()).toBeNull();
  });

  it('keeps what was typed in the place\'s own area while it is covered', () => {
    draw({ place: 'usage' });
    const field = host.querySelector<HTMLInputElement>('.shell-usage__filter input')!;
    act(() => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field, 'max'); field.dispatchEvent(new Event('input', { bubbles: true })); });
    act(() => ring().click());
    act(() => ring().click());
    expect(host.querySelector('.shell-usage__filter input')).toBe(field);
    expect(field.value).toBe('max');
  });

  it('gives Settings its find field back on Ctrl+F', () => {
    draw({ place: 'settings' });
    const field = host.querySelector<HTMLInputElement>('input[data-settings-find]')!;
    act(() => ring().click());
    act(() => { document.dispatchEvent(new KeyboardEvent('keydown', { key: 'f', ctrlKey: true, bubbles: true, cancelable: true })); });
    expect(side()).toBeNull();
    expect(document.activeElement).toBe(field);
  });

  it('says the figures are the last known while the window is not connected', () => {
    draw({ link: 'offline' });
    expect(ring().dataset.health).toBe('none');
    expect(ring().title).toBe('Machine health: Not connected, last known: Build server: Disk / is almost full, 2.4 GB free, and 1 more');
    act(() => ring().click());
    expect(side()!.querySelector('[data-health-stale]')).not.toBeNull();
    expect(side()!.querySelector('.shell-dot--on')).toBeNull();
  });

  it('says when an offline machine was last seen, and nothing when it never was', () => {
    const away = (id: string, lastSeenMs: number): MachineModel => ({ ...machines[0]!, id, name: id, online: false, lastSeenMs });
    draw({ list: [away('never', 0), away('once', 1)] });
    act(() => ring().click());
    act(() => side()!.querySelector<HTMLButtonElement>('[data-health-group="offline"] .ide-group__head button')!.click());
    expect(side()!.querySelector('[data-machine-health-row="never"]')!.textContent).toBe('never');
    expect(side()!.querySelector('[data-machine-health-row="once"] [data-last-seen]')).not.toBeNull();
  });

  it('says a full disk has 0 B free, and puts only phrasing content in a row\'s button', () => {
    const full = machines.filter((m) => m.online && m.machine).map((m) => ({ ...m, machine: { ...m.machine!, disks: m.machine!.disks.map((d) => ({ ...d, free: 0 })) } }));
    draw({ list: full });
    expect(ring().title).toContain('0 B free');
    act(() => ring().click());
    expect(side()!.querySelector('[data-machine-health-row] :is(ul, li, div, p)')).toBeNull();
  });

  it('counts a busy CPU once per reading, over however many draws', () => {
    const busy = (atMs: number) => machines.filter((m) => m.online && m.machine).slice(0, 1).map((m) => ({ ...m, machine: { ...m.machine!, disks: [], memAvailable: m.machine!.memTotal, cpuBusy: 950, atMs } }));
    draw({ list: busy(1) });
    draw({ list: busy(1) });
    expect(ring().dataset.health).toBe('ok');
    draw({ list: busy(2) });
    draw({ list: busy(2) });
    expect(ring().dataset.health).toBe('busy');
  });

  it('draws a busy CPU\'s bar in the tone of its words, as the memory\'s is', () => {
    const busy = (atMs: number) => machines.filter((m) => m.online && m.machine).slice(0, 1).map((m) => ({ ...m, machine: { ...m.machine!, disks: [], memAvailable: m.machine!.memTotal, cpuBusy: 950, atMs } }));
    draw({ list: busy(1) });
    draw({ list: busy(2) });
    act(() => ring().click());
    const row = side()!.querySelector('[data-health-group="attention"] [data-machine-health-row]')!;
    expect(row.querySelector('[data-kind="cpu-high"]')).not.toBeNull();
    const [cpu, ram] = row.querySelectorAll<HTMLElement>('.machine-health-meter');
    expect(cpu!.dataset.tone).toBe('busy');
    expect(ram!.dataset.tone).toBeUndefined();
  });

  it('draws the ring again only when what it shows changes', () => {
    draw();
    const first = ringDraws.n;
    // Fifty unrelated changes (an agent's state, a new state object each time): the ring is not drawn again.
    for (let i = 0; i < 50; i++) draw({ fleet: demoAgents.map((a, j) => (j === 0 ? { ...a, state: i % 2 ? 'idle' : 'working' } : a)) });
    expect(ringDraws.n).toBe(first);
    // A new reading that changes the words draws it once.
    const healed = machines.map((m) => (m.machine ? { ...m, machine: { ...m.machine, disks: m.machine.disks.map((d) => ({ ...d, free: d.total / 2 })), memAvailable: m.machine.memTotal, cpuBusy: 100, atMs: 2 } } : m));
    draw({ list: healed });
    expect(ringDraws.n).toBe(first + 1);
    expect(ring().dataset.health).toBe('ok');
  });
});
