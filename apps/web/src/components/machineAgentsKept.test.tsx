// @vitest-environment jsdom
// t-17307: the phone's All machine cards must keep what the person opened while visiting another page.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import type { MachineModel } from '../net/view';
import { MachineDisclosureProvider } from '../shell/machineDisclosure';
import { MachinesList } from '../shell/MachinesList';
import { machineHealth } from '../net/machineHealth';
import { NetworkView } from './NetworkView';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const now = 100_000;
const machine = (id: string): MachineModel => ({ id, name: id, os: 'windows', online: true, agentsRunning: 1, lastSeenMs: now });
const machines = [machine('desk'), machine('laptop')];
const agents: AgentTileModel[] = machines.map(m => ({ id: `${m.id}/agent-1`, name: `${m.name} helper`, machine: m.name,
  machineId: m.id, kind: 'codex', accent: 'var(--agent-teal)', workspace: '/own-test', state: 'idle', preview: '', terminal: true }));

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); });

const draw = (screen: 'all' | 'plans' | 'desktop' = 'all', focus?: string, list = machines) => act(() => root.render(
  <MachineDisclosureProvider>{screen === 'all'
    ? <NetworkView machines={list} agents={agents} hubName="own-test" now={now} live={false} focus={focus} />
    : screen === 'desktop' ? <MachinesList machines={list} fleet={agents} health={machineHealth(list, new Map())} now={now} live={false} />
    : <p>Plans</p>}</MachineDisclosureProvider>));
const group = (id: string) => host.querySelector<HTMLDetailsElement>(`#machine-${id} details`)!;
const press = async (id: string) => {
  await act(async () => { group(id).querySelector('summary')!.click(); await new Promise(resolve => setTimeout(resolve, 0)); });
};

describe('the phone machine card agent groups during this window visit', () => {
  it('keeps an opened group when All returns after another tab unmounted the cards', async () => {
    draw();
    expect(group('desk').open).toBe(false);
    await press('desk');
    expect(group('desk').open).toBe(true);
    draw('plans');
    expect(host.querySelector('details')).toBeNull();
    draw();
    expect(group('desk').open).toBe(true);
    expect(group('laptop').open).toBe(false);
  });

  it('keeps the group after visiting the machine details', async () => {
    draw();
    await press('desk');
    draw('all', 'desk');
    expect(host.querySelector('#machine-laptop')).toBeNull();
    draw();
    expect(group('desk').open).toBe(true);
  });

  it('keeps independent choices and a deliberate close across page changes', async () => {
    draw();
    await press('desk');
    await press('laptop');
    await press('desk');
    expect(group('desk').open).toBe(false);
    expect(group('laptop').open).toBe(true);
    draw('plans');
    draw();
    expect(group('desk').open).toBe(false);
    expect(group('laptop').open).toBe(true);
  });

  it('follows machine identity when the list refreshes or briefly filters a machine away', async () => {
    draw();
    await press('desk');
    draw('all', undefined, machines.slice(1));
    draw('all', undefined, machines.map(m => ({ ...m, name: `${m.name} renamed` })).reverse());
    expect(group('desk').open).toBe(true);
    expect(group('laptop').open).toBe(false);
  });

  it('starts closed in a new window visit', async () => {
    draw();
    await press('desk');
    act(() => root.unmount());
    root = createRoot(host);
    draw();
    expect(group('desk').open).toBe(false);
    expect(group('laptop').open).toBe(false);
  });

  it('keeps phone groups and wide-window rows while changing between the two layouts', async () => {
    draw();
    await press('desk');
    draw('desktop');
    act(() => host.querySelector<HTMLButtonElement>('#machine-laptop .machine-list__toggle')!.click());
    expect(host.querySelector('#machine-laptop')!.hasAttribute('data-expanded')).toBe(true);
    draw();
    expect(group('desk').open).toBe(true);
    expect(group('laptop').open).toBe(false);
    draw('desktop');
    expect(host.querySelector('#machine-laptop')!.hasAttribute('data-expanded')).toBe(true);
  });
});
