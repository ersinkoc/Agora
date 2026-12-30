// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { setStartGrantAccess, START_GRANT_CAPABILITY, type StartGrantInForce } from '../net/startGrant';
import { closeContextMenu, ContextMenuHost } from '../layout/ContextMenu';
import type { AgentTileModel } from '../model';
import type { MachineFigures, MachineModel } from '../net/view';
import { MachinesPage } from '../screens';
import { MachineDisclosureProvider } from '../shell/machineDisclosure';
import { PHONE_QUERY } from './width';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const GB = 1024 ** 3;
const NOW = Date.now();
const figures = (over: Partial<MachineFigures> = {}): MachineFigures => ({
  cpuCount: 8, cpuBusy: 200, memTotal: 16 * GB, memAvailable: 12 * GB, workspaces: 0, atMs: NOW,
  disks: [{ mount: '/', total: 500 * GB, free: 300 * GB, data: true, workspaces: true }], ...over,
});
const machine = (id: string, over: Partial<MachineModel> = {}): MachineModel => ({
  id, name: id, os: 'linux', online: true, agentsRunning: 1, lastSeenMs: NOW - 4000, build: '0.3.110', machine: figures(), ...over,
});
const agent = (id: string, machineId: string): AgentTileModel => ({
  id, name: id, machineId, machine: 'same host', accent: 'var(--text-muted)', workspace: '', state: 'working', preview: '',
});
let host: HTMLElement;
let root: Root;
let narrow: boolean;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  narrow = true;
  vi.stubGlobal('matchMedia', (query: string) => ({ matches: query === PHONE_QUERY && narrow, media: query,
    addEventListener: () => {}, removeEventListener: () => {} }));
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => { closeContextMenu(); root.unmount(); }); setStartGrantAccess(undefined); host.remove(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });
function draw(over: Partial<Parameters<typeof MachinesPage>[0]> = {}) {
  act(() => root.render(<MachineDisclosureProvider><MachinesPage machines={[machine('laptop')]} onBack={() => {}} {...over} /><ContextMenuHost /></MachineDisclosureProvider>));
}
const row = (id = 'laptop') => host.querySelector<HTMLElement>(`[data-phone-machine-row="${id}"]`)!;

describe('Machines All on the phone', () => {
  it('keeps the existing wide standalone MachinesPage renderer and changes only at phone width', () => {
    narrow = false; draw();
    expect(host.querySelector('[data-phone-machine-list]')).toBeNull();
    expect(host.querySelector('.machines__grid .machine-card')).not.toBeNull();
    narrow = true; draw(); expect(row()).not.toBeNull();
    narrow = false; draw(); expect(host.querySelector('[data-phone-machine-list]')).toBeNull();
    expect(host.querySelector('.machines__grid .machine-card')).not.toBeNull();
  });

  it('keeps the extra phone Overview notices outside the wide Overview', () => {
    narrow = false;
    draw({ machines: [machine('laptop', { rootStep: { build: '0.3.120', command: 'administrator-step-fixture' },
      agentNamespaces: { code: 'userns_restricted' }, memoryBytes: GB })], focus: 'laptop' });
    const overview = host.querySelector<HTMLElement>('#machine-laptop[data-part=overview]');
    expect(overview).not.toBeNull();
    expect(overview?.getAttribute('aria-label')).toBe('laptop');
    expect(overview?.textContent).toContain('Linux');
    expect(overview!.querySelector('[data-root-step]')).toBeNull();
    expect(overview!.querySelector('[data-agent-namespaces]')).toBeNull();
    expect(overview!.querySelector('[data-machine-health-reasons]')).toBeNull();
  });
  it('puts the version beside the name once, with full machine identity and its real detail address', () => {
    draw({ machines: [machine('node-7', { name: 'A very long machine name', hostname: 'same host' })] });
    const r = row('node-7');
    expect(r.querySelector('.machine-phone-row__head')?.textContent).toContain('A very long machine name0.3.110');
    expect(r.textContent?.match(/0\.3\.110/g)).toHaveLength(1);
    expect(r.querySelector('.machine-phone-row__facts')).toBeNull();
    expect(r.querySelector('.machine-phone-row__name')?.getAttribute('href')).toBe('#/machines/node-7');
    expect(r.querySelector('.machine-phone-row__name')?.getAttribute('aria-label')).toContain('node-7');
    expect(r.querySelector('[data-agent-use], [data-machine-inline]')).toBeNull();
    draw({ machines: [machine('node-7', { name: 'A very long machine name', hostname: 'same host' })], focus: 'node-7' });
    expect(host.querySelector('[data-part=overview]')?.textContent).toContain('same host');
    expect(host.querySelector('[data-part=overview]')?.textContent).toContain('node-7');
  });

  it('opens the machine page from the row, name and complete agent count; action presses keep their own meaning', () => {
    const visit = vi.fn(), start = vi.fn(), terminal = vi.fn();
    draw({ onNavigate: visit, onStart: start, onNewTerminal: terminal, agents: [agent('a1', 'laptop')] });
    act(() => row().dispatchEvent(new MouseEvent('click', { bubbles: true, button: 0 })));
    expect(visit).toHaveBeenLastCalledWith('#/machines/laptop');
    visit.mockClear();
    act(() => row().querySelector<HTMLAnchorElement>('.machine-phone-row__name')!.click());
    act(() => row().querySelector<HTMLAnchorElement>('.machine-phone-row__agents')!.click());
    expect(visit.mock.calls).toEqual([['#/machines/laptop'], ['#/machines/laptop']]);
    visit.mockClear();
    act(() => row().querySelector<HTMLButtonElement>('[data-machine-start]')!.click());
    act(() => row().querySelector<HTMLButtonElement>('[data-machine-terminal]')!.click());
    expect(start.mock.calls).toEqual([['laptop']]); expect(terminal.mock.calls).toEqual([['laptop']]);
    expect(visit).not.toHaveBeenCalled();
    act(() => row().dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true })));
    expect(visit).not.toHaveBeenCalled();
  });

  it('does not open a machine while the person is selecting its words', () => {
    const visit = vi.fn(); draw({ onNavigate: visit });
    const selection = window.getSelection()!, range = document.createRange();
    range.selectNodeContents(row().querySelector('.machine-phone-row__name')!);
    selection.removeAllRanges(); selection.addRange(range);
    act(() => row().dispatchEvent(new MouseEvent('click', { bubbles: true })));
    expect(visit).not.toHaveBeenCalled(); selection.removeAllRanges();
  });

  it('keeps three named direct actions and shows only the highest-priority reason in a compact row', () => {
    draw({ machines: [machine('laptop', { machine: figures({ memAvailable: GB,
      disks: [{ mount: '/', total: 500 * GB, free: 4 * GB, data: true, workspaces: true }] }) })], onStart: () => {}, onNewTerminal: () => {} });
    expect(row().querySelectorAll('.machine-phone-row__reason')).toHaveLength(1);
    expect(row().querySelector('.machine-phone-row__reason')?.getAttribute('data-kind')).toBe('ram-critical');
    for (const selector of ['.machine-card__actions a', '[data-machine-start]', '[data-machine-terminal]']) {
      expect(row().querySelector(selector)?.getAttribute('aria-label')).toContain('laptop');
    }
  });

  it('keeps all colour choices behind the row dot, including the existing Custom dialog door', () => {
    draw({ machines: [machine('laptop'), machine('other')] });
    act(() => row().querySelector<HTMLButtonElement>('[data-machine-frame-colour]')!.click());
    const menu = document.querySelector('[role=menu]')!;
    expect(menu.textContent).toContain('Custom');
    expect(menu.querySelectorAll('[role=menuitemradio]').length).toBeGreaterThanOrEqual(4);
  });

  it('retains the four independently folded health groups and the separate old-machine section', () => {
    draw({ machines: [machine('attention', { machine: figures({ memAvailable: GB }) }), machine('fine'),
      machine('missing', { machine: undefined }), machine('offline', { online: false }),
      machine('old', { online: false, lastSeenMs: NOW - 3 * 86400000 })] });
    expect([...host.querySelectorAll('[data-health-group]')].map(g => g.getAttribute('data-health-group'))).toEqual(['attention', 'fine', 'missing', 'offline']);
    expect(row('missing').textContent).not.toMatch(/CPU.*0%/);
    expect(row('offline')).toBeNull();
    const fold = host.querySelector<HTMLButtonElement>('[data-health-group=offline] .ide-group__head button')!;
    act(() => fold.click());
    expect(row('offline').textContent).toContain('Offline');
    expect(host.querySelector('.machines-old')?.textContent).toContain('old');
    act(() => fold.click()); expect(row('offline')).toBeNull();
  });

  it('keeps the agent stack and count scoped by enrolled id when two machines share a host name', () => {
    const held = [agent('a1', 'one'), agent('a2', 'one'), agent('a3', 'one'), agent('a4', 'one'), agent('other', 'two')];
    draw({ machines: [machine('one', { name: 'same host' }), machine('two', { name: 'same host' })], agents: held });
    expect(row('one').querySelector('.machine-phone-row__agents')?.textContent).toContain('4');
    expect(row('two').querySelector('.machine-phone-row__agents')?.textContent).toContain('1');
    expect(row('one').querySelector('.machine-phone-row__faces')?.children).toHaveLength(3);
    expect(row('two').querySelector('.machine-phone-row__faces')?.children).toHaveLength(1);
  });

  it('keeps duplicate owner names identifiable before their direct actions', () => {
    const start = vi.fn();
    draw({ machines: [machine('one', { name: 'Same display', hostname: 'same.host' }),
      machine('two', { name: 'Same display', hostname: 'same.host' })], onStart: start });
    for (const id of ['one', 'two']) {
      const code = row(id).querySelector('.machine-phone-row__name code');
      expect(code?.textContent).toBe(id);
      expect(code?.closest('.sr-only, [aria-hidden=true]')).toBeNull();
      act(() => row(id).querySelector<HTMLButtonElement>('[data-machine-start]')!.click());
    }
    expect(start.mock.calls).toEqual([['one'], ['two']]);
  });

  it('preserves fleet app-memory share on phone Overview', () => {
    draw({ machines: [machine('one', { memoryBytes: GB, machine: figures({ memAvailable: 8 * GB }) }),
      machine('two', { memoryBytes: 3 * GB })], focus: 'one' });
    const bar = host.querySelector<HTMLElement>('[data-phone-memory-share] [role=img]');
    expect(bar?.getAttribute('aria-label')).toBe(t('machine-memory-share', { percent: 25 }));
    expect(bar?.firstElementChild?.getAttribute('style')).toContain('25%');
    expect(bar?.getAttribute('aria-label')).not.toBe(t('machine-memory-share', { percent: 100 }));
  });

  it('keeps the phone health disclosure when visiting a machine and returning to All', () => {
    const machines = [machine('laptop'), machine('offline', { online: false })];
    draw({ machines });
    expect(row('offline')).toBeNull();
    act(() => host.querySelector<HTMLButtonElement>('[data-health-group=offline] .ide-group__head button')!.click());
    expect(row('offline')).not.toBeNull();
    draw({ machines, focus: 'laptop' });
    expect(host.querySelector('[data-phone-machine-list]')).toBeNull();
    draw({ machines });
    expect(row('offline')).not.toBeNull();
    expect(host.querySelector('[data-health-group=offline] button')?.getAttribute('aria-expanded')).toBe('true');
  });

  it('keeps the sustained CPU reason when opening Overview from the compact list', () => {
    draw({ machines: [machine('laptop', { machine: figures({ cpuBusy: 950, atMs: NOW }) })] });
    expect(row().querySelector('[data-kind=cpu-high]')).toBeNull();
    const machines = [machine('laptop', { machine: figures({ cpuBusy: 950, atMs: NOW + 60_000 }) })];
    draw({ machines });
    expect(row().querySelector('[data-kind=cpu-high]')).not.toBeNull();
    draw({ machines, focus: 'laptop' });
    expect(host.querySelector('[data-machine-health-reasons] [data-kind=cpu-high]')).not.toBeNull();
    draw({ machines });
    expect(row().querySelector('[data-kind=cpu-high]')).not.toBeNull();
  });

  it('keeps the installed takeover permission visible and opens Permissions with one press', () => {
    const visit = vi.fn();
    draw({ machines: [machine('laptop', { takeOver: { allowed: true, serial: 1, signer: 'device' } })], onNavigate: visit });
    const mark = row().querySelector<HTMLAnchorElement>('[data-machine-permissions]')!;
    expect(mark.getAttribute('aria-label')).toContain(t('take-over-line'));
    expect(mark.getAttribute('aria-label')).toContain('laptop');
    expect(mark.hasAttribute('title')).toBe(false);
    act(() => mark.click());
    expect(visit.mock.calls).toEqual([['#/machines/laptop/permissions']]);
    draw({ onNavigate: visit });
    expect(row().querySelector('[data-machine-permissions]')).toBeNull();
  });

  it('retains existing start-grant facts and their unknown state without granting or ending anything', async () => {
    const visit = vi.fn(), set = vi.fn(), end = vi.fn(), stopStarted = vi.fn();
    const grant: StartGrantInForce = { projectId: 'p', grantId: 'g', who: ['any'], kinds: ['codex'], folders: ['/work'],
      skipPermissions: false, maxRunning: 2, startsPerHour: 4, quotaPercent: 80, expiresAtMs: NOW + 86400000, running: 0, startsThisHour: 0 };
    const list = vi.fn(async () => [grant]);
    setStartGrantAccess({ projects: () => [], list, kinds: async () => [], set, end, stopStarted });
    const m = machine('laptop', { capabilities: [START_GRANT_CAPABILITY] });
    await act(async () => { draw({ machines: [m], onNavigate: visit }); });
    const mark = row().querySelector<HTMLAnchorElement>('[data-machine-permissions]')!;
    expect(mark.getAttribute('aria-label')).toContain(t('machine-phone-start-grants', { count: 1 }));
    expect(list).toHaveBeenCalledWith('laptop');
    act(() => mark.click());
    expect(visit).toHaveBeenLastCalledWith('#/machines/laptop/permissions');
    await act(async () => {
      setStartGrantAccess({ projects: () => [], list: async () => { throw new Error('unavailable'); }, kinds: async () => [], set, end, stopStarted });
    });
    expect(row().querySelector('[data-machine-permissions]')?.getAttribute('aria-label')).toContain(t('start-grant-unknown'));
    expect(set).not.toHaveBeenCalled();
    expect(end).not.toHaveBeenCalled();
    expect(stopStarted).not.toHaveBeenCalled();
  });

  it('uses the existing reader once per eligible machine in a hundred-machine list', async () => {
    let active = 0, peak = 0;
    const finish: (() => void)[] = [];
    const list = vi.fn((_nodeId: string) => new Promise<StartGrantInForce[]>(resolve => {
      active++; peak = Math.max(peak, active);
      finish.push(() => { active--; resolve([]); });
    }));
    const set = vi.fn(), end = vi.fn(), stopStarted = vi.fn();
    setStartGrantAccess({ projects: () => [], list, kinds: async () => [], set, end, stopStarted });
    draw({ machines: Array.from({ length: 100 }, (_, i) => machine(`node-${i}`, { capabilities: [START_GRANT_CAPABILITY] })) });
    expect(list).toHaveBeenCalledTimes(100);
    expect(new Set(list.mock.calls.map(args => args[0])).size).toBe(100);
    expect(peak).toBe(100);
    await act(async () => { finish.forEach(done => done()); });
    expect(active).toBe(0);
    expect(set).not.toHaveBeenCalled();
    expect(end).not.toHaveBeenCalled();
    expect(stopStarted).not.toHaveBeenCalled();
  });

  it('keeps manual update progress and rollback failures on the compact row', () => {
    draw({ machines: [machine('laptop', { update: { stage: 'downloading', version: '0.3.120', code: '', atMs: NOW, byPolicy: false } })] });
    expect(row().querySelector('[data-machine-update=working]')?.textContent).toContain('0.3.120');
    draw({ machines: [machine('laptop', { update: { stage: 'put_back', version: '0.3.120', code: '', atMs: NOW, byPolicy: false } })] });
    expect(row().querySelector('[data-machine-update=failed]')?.textContent).toContain('0.3.120');
  });

  it('keeps existing card notices linked to their pages and the fleet administrator link useful', () => {
    const visit = vi.fn();
    const m = machine('laptop', { tunnel: 'unreachable', rootStep: { build: '0.3.120', command: 'administrator-step-fixture' } });
    draw({ machines: [m], onNavigate: visit });
    act(() => row().querySelector<HTMLAnchorElement>('[data-machine-notice=overview]')!.click());
    expect(visit).toHaveBeenLastCalledWith('#/machines/laptop');
    act(() => row().querySelector<HTMLAnchorElement>('[data-machine-notice=updates]')!.click());
    expect(visit).toHaveBeenLastCalledWith('#/machines/laptop/updates');
    draw({ machines: [m], focus: 'laptop' });
    expect(host.querySelector('[data-root-step]')?.textContent).toContain('administrator-step-fixture');
    expect(host.querySelector('[data-tunnel]')).not.toBeNull();
  });

  it('says why an automatic update is not running before opening its existing page', () => {
    const visit = vi.fn();
    for (const reason of ['supervisor', 'channel', 'unreadable']) {
      draw({ machines: [machine('laptop', { updateAuto: 'stable', updateAutoOff: reason })], onNavigate: visit });
      const notice = row().querySelector<HTMLAnchorElement>('[data-machine-notice=updates]')!;
      const words = t('machine-phone-update-off', { reason });
      expect(notice.textContent).toContain(words);
      expect(notice.textContent).not.toBe(t('machine-tab-updates'));
      expect(notice.getAttribute('aria-label')).toContain(words);
      act(() => notice.click());
      expect(visit).toHaveBeenLastCalledWith('#/machines/laptop/updates');
    }
  });

  it('opens the existing machine menu with Shift+F10 and right click without starting or visiting anything', () => {
    const start = vi.fn(), terminal = vi.fn(), visit = vi.fn();
    draw({ onStart: start, onNewTerminal: terminal, onNavigate: visit });
    act(() => row().dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'F10', shiftKey: true })));
    expect(document.querySelector('[role=menu]')?.textContent).toContain('Start an agent here');
    expect(start).not.toHaveBeenCalled(); expect(visit).not.toHaveBeenCalled();
    act(() => window.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Escape' })));
    act(() => row().dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2 })));
    expect(document.querySelector('[role=menu]')?.textContent).toContain('New terminal');
    expect(terminal).not.toHaveBeenCalled();
  });

  it('keeps helper-grant forms on Permissions and labels disconnected readings', () => {
    const held = vi.fn(async () => []);
    draw({ live: false, heldGrants: held, revokeHeld: async () => {}, machines: [machine('laptop')] });
    expect(held).not.toHaveBeenCalled();
    expect(host.querySelector('[data-health-stale]')).not.toBeNull();
    expect(row().hasAttribute('data-stale')).toBe(true);
    expect(row().textContent).not.toContain('Online');
    expect(row().querySelector('.machine-phone-row__note')).not.toBeNull();
  });

  it('keeps each detail page separate, addressable and outside the compact list', () => {
    for (const part of ['overview', 'updates', 'permissions', 'settings'] as const) {
      draw({ focus: 'laptop', part });
      expect(host.querySelector('[data-phone-machine-list]')).toBeNull();
      expect(host.querySelector(`[data-machine-part="${part}"][aria-current=page]`)).not.toBeNull();
      expect(host.querySelector(`[data-part="${part}"]`)).not.toBeNull();
      expect([...host.querySelectorAll('[data-machine-part]')].map(t => t.getAttribute('data-machine-part'))).toEqual(['overview', 'updates', 'permissions', 'settings']);
    }
  });
});
