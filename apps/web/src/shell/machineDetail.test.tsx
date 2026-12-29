// @vitest-environment jsdom
// ADR-0024 Amendment C (S3): a chosen machine in the Machines place is one detail: one head (its system, name and state) and its parts as
// tabs (Overview, Updates, Permissions, Settings last), each drawn by the window's own machine parts (`ShellHost.machine`), so the old
// Manage page and the place never differ. The item carries the part: `<id>` is Overview, `<id>/updates` the Updates tab.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents, demoMachines } from '../fixtures';
import { setLanguage } from '../i18n';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { machineItem, type MachinePart } from './machineItem';
import { NetworkView } from '../components/NetworkView';
import type { PairingUi } from '../components/Pairing';
import { PLACES } from './places';
import { Shell } from './Shell';
import type { PlaceProps, ShellHost } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const state: PanelState = { fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: Date.now(), link: 'live' };
const draw = (item: string | undefined, machine?: ShellHost['machine'], go = vi.fn(), updateAllAgents?: ShellHost['updateAllAgents'], machineList?: ShellHost['machineList']) => {
  const props: PlaceProps = { state, sources: {}, actions: { openAgent: () => {} } as unknown as HostActions, nav: { place: 'machines', item, go },
    host: { workspace: () => null, panel: () => null, agentList: () => null, ...(machine ? { machine, machineList, updateAllAgents } : {}) } };
  act(() => root.render(<Shell places={PLACES} props={props} start={null} end={null} onSide={() => {}} />));
  return go;
};
const tabs = () => [...host.querySelectorAll<HTMLElement>('main nav a, main nav button')];

it('uses the existing host clock to expire success while the ordinary version and actions remain', () => {
  const at = Date.now();
  const m: MachineModel = { id: 'clocked', name: 'Clocked', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: at,
    build: '0.3.110', update: { version: '0.3.110', stage: 'done', code: '', atMs: at } };
  let clock = at + 9 * 60_000;
  const main = PLACES.find(place => place.id === 'machines')!.Main;
  const Main = main;
  const props: PlaceProps = { state: { ...state, machines: [m], now: at }, sources: {}, actions: { openAgent: () => {} } as unknown as HostActions,
    nav: { place: 'machines', go: vi.fn() }, host: { workspace: () => null, panel: () => null, agentList: () => null, machine: () => null,
      machineList: layout => layout.body?.(() => null, undefined, clock) } };
  act(() => root.render(<Main {...props} />));
  expect(host.querySelector('[data-machine-update=done]')).not.toBeNull();
  const link = host.querySelector('[data-machine-page]');
  clock = at + 10 * 60_000;
  act(() => root.render(<Main {...props} />));
  expect(host.querySelector('[data-machine-update]')).toBeNull();
  expect(host.querySelector('.machine-list__brief code')?.textContent).toBe('0.3.110');
  expect(host.querySelector('[data-machine-page]')).toBe(link);
});

describe('a machine’s item', () => {
  it('names the machine, then the part of its details (Overview when none)', () => {
    expect(machineItem(undefined)).toEqual({ part: 'overview', all: 'health' });
    expect(machineItem('plans')).toEqual({ part: 'overview', all: 'plans' });
    // A machine whose id is a tab's word is that machine.
    expect(machineItem('map', ['map'])).toEqual({ id: 'map', part: 'overview' });
    expect(machineItem('build')).toEqual({ id: 'build', part: 'overview' });
    expect(machineItem('build/updates')).toEqual({ id: 'build', part: 'updates' });
    expect(machineItem('build/settings')).toEqual({ id: 'build', part: 'settings' });
    // A slash that names no part belongs to the id.
    expect(machineItem('a/b')).toEqual({ id: 'a/b', part: 'overview' });
  });
});

describe('a machine’s details in the Machines place', () => {
  it('has one head and four tabs, Settings last, and draws the chosen part with the window’s machine parts', () => {
    const machine = vi.fn((id: string | undefined, part: string) => <p data-drawn={`${id}:${part}`} />);
    draw('build/permissions', machine);
    const head = host.querySelector('main .shell-main-head');
    expect(head?.querySelector('h2')?.textContent).toBe(demoMachines.find((m) => m.id === 'build')?.name);
    expect(head?.textContent).toContain('Online');
    expect(tabs().map((t) => t.textContent)).toEqual(['Overview', 'Updates', 'Permissions', 'Settings']);
    expect(host.querySelector('main nav')?.getAttribute('aria-label')).toContain('details');
    expect(tabs().find((t) => t.getAttribute('aria-current') === 'page')?.textContent).toBe('Permissions');
    expect(host.querySelector('[data-drawn]')?.getAttribute('data-drawn')).toBe('build:permissions');
    // The crumb still names the machine with a part in the item.
    expect(machine).toHaveBeenCalledWith('build', 'permissions');
  });

  it('goes to a part by its tab, and Overview leaves the part out of the item', () => {
    const go = draw('build/updates', () => null);
    act(() => tabs()[3]?.click());
    expect(go).toHaveBeenLastCalledWith('machines', 'build/settings');
    act(() => tabs()[0]?.click());
    expect(go).toHaveBeenLastCalledWith('machines', 'build');
  });

  it('keeps the rows and the Manage link where the window draws no machine parts', () => {
    draw('build');
    expect(tabs()).toHaveLength(0);
    expect(host.querySelector('main .shell-machine a[href="#/machines/build"]')).not.toBeNull();
  });
});

describe('All machines in the Machines place', () => {
  it('uses the All list seam while retaining the fleet action in the same header', () => {
    const machine = vi.fn(() => null);
    const machineList: ShellHost['machineList'] = layout => <>{layout.head(<button data-test-fleet>Update machines</button>)}{layout.body?.(() => null)}</>;
    draw(undefined, machine, vi.fn(), undefined, machineList);
    expect(tabs().map(t => t.textContent)).toEqual(['All', 'Plans', 'Jobs', 'Updates', 'Map']);
    expect(host.querySelectorAll('main .shell-main-head [data-test-fleet]')).toHaveLength(1);
    expect(host.querySelector('main [data-machine-list] [data-machine-page]')).not.toBeNull();
    expect(machine).not.toHaveBeenCalled();
  });
  it('has Health, Plans and Map as tabs under one head, Health first', () => {
    const go = draw(undefined, () => null);
    expect(tabs().map((t) => t.textContent)).toEqual(['Health', 'Plans', 'Map']);
    expect(host.querySelector('[data-machines-tab="health"] [data-machine-health-side="main"]')).not.toBeNull();
    act(() => tabs()[1]?.click());
    expect(go).toHaveBeenLastCalledWith('machines', 'plans');
    draw('plans', () => null, go);
    expect(host.querySelector('[data-machines-tab="plans"] [data-usage-all="tab"]')).not.toBeNull();
    act(() => tabs()[0]?.click());
    expect(go).toHaveBeenLastCalledWith('machines', undefined);
  });
  it('keeps the agent updater in the fleet heading and off an individual machine', () => {
    const update = <button data-test-update="">Update all agents</button>;
    for (const item of [undefined, 'plans', 'map']) {
      draw(item, () => null, vi.fn(), update);
      expect(host.querySelectorAll('main .shell-main-head [data-test-update]')).toHaveLength(1);
    }
    draw(state.machines[0]!.id, () => null, vi.fn(), update);
    expect(host.querySelector('[data-test-update]')).toBeNull();
  });
  it('draws the lines about every machine (Update all, the release, requests to join) above its tabs, on each tab', () => {
    const machine = vi.fn((id: string | undefined, part: string) => <p data-drawn={`${id ?? 'every'}:${part}`} />);
    for (const item of [undefined, 'plans', 'map']) {
      draw(item, machine);
      const lines = host.querySelector('main [data-drawn="every:overview"]');
      expect(lines, String(item)).not.toBeNull();
      expect(lines?.compareDocumentPosition(host.querySelector('main nav.kit-tabs') as Node), String(item)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    }
  });
});

describe('one part of a machine’s details, as the window draws it', () => {
  const titles = () => [...host.querySelectorAll('.machine-section-title')].map((h) => h.textContent);
  const part = (p?: MachinePart) => act(() => root.render(<NetworkView machines={demoMachines as MachineModel[]} agents={demoAgents} hubName="hub" focus="build" part={p} now={Date.now()} onStart={() => {}} />));
  it('shows only the chosen part, without the card’s head; without a part, every part with the head (the old page)', () => {
    part();
    const all = titles();
    expect(host.querySelector('.machine-card__head')).not.toBeNull();
    expect(all).toEqual(expect.arrayContaining(['Machine settings', 'Maintenance', 'Resources and agents']));
    part('settings');
    expect(host.querySelector('.machine-card__head')).toBeNull();
    expect(titles()).toEqual(['Machine settings']);
    part('updates');
    expect(titles()).toEqual(['Maintenance']);
    part('overview');
    expect(titles()).toEqual(['Resources and agents']);
    expect(host.querySelector('[data-part="overview"] p.text-muted')?.textContent).not.toBe('');
    expect(host.querySelector('[data-part="overview"]')?.getAttribute('aria-label')).toBe(demoMachines.find((m) => m.id === 'build')?.name);
  });
});


it('preserves a pending browser trust choice across All, Map and Plans', async () => {
  const onAnswer = vi.fn(async () => 'ok' as const);
  const pairing: PairingUi = {
    cards: [{ id: 'm7-pending-browser', pairId: new Uint8Array([1]), kind: 'browser', name: 'Pending browser',
      address: '127.0.0.1', number: '123456', expiresMs: state.now + 3_600_000,
      device: { deviceId: 'm7-browser', name: 'Browser', publicKey: new Uint8Array(32).fill(1) } }],
    recent: [], offline: false, canTrust: true, onAnswer,
  };
  const machineList: ShellHost['machineList'] = layout => <NetworkView machines={state.machines} agents={state.fleet}
    hubName="hub" now={state.now} owner fleetLines pairing={pairing} list={layout} />;
  const machine: ShellHost['machine'] = () => null;
  const go = vi.fn();
  draw(undefined, machine, go, undefined, machineList);
  // The actual card computes the public device fingerprint before offering the trust choice.
  await vi.waitFor(() => expect(host.querySelector('main input[type=checkbox]')).not.toBeNull());
  const trust = host.querySelector<HTMLInputElement>('main input[type=checkbox]')!;
  expect(trust).not.toBeNull(); expect(trust.checked).toBe(false);
  act(() => trust.click()); expect(trust.checked).toBe(true);
  for (const item of ['map', 'plans', undefined]) {
    draw(item, machine, go, undefined, machineList);
    expect(host.querySelector('main input[type=checkbox]')).toBe(trust);
    expect(trust.checked).toBe(true);
  }
  expect(onAnswer).not.toHaveBeenCalled();
});
