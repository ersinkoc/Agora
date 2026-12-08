// @vitest-environment jsdom
// t-4271 (the t-4232 gap audit, item 12): Machines has a second area like the other places: All machines, then each machine with its
// state, the hub's first; a row chooses the machine the main area shows (the crumb names it), All machines shows every one.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { demoAgents, demoMachines } from '../fixtures';
import { setLanguage } from '../i18n';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { machineOrder } from './MachinesPlace';
import { PLACES } from './places';
import { Shell } from './Shell';
import type { PlaceProps } from './place';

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
const draw = (item: string | undefined, go = vi.fn()) => {
  const props: PlaceProps = { state, sources: {}, actions: { openAgent: () => {} } as unknown as HostActions, nav: { place: 'machines', item, go }, host: { workspace: () => null, panel: () => null, agentList: () => null } };
  act(() => root.render(<Shell places={PLACES} props={props} start={null} end={null} onSide={() => {}} />));
  return go;
};
const rows = () => [...host.querySelectorAll<HTMLElement>('aside.shell-side .shell-list > *')];
const shown = () => [...host.querySelectorAll('main .shell-machine')].map((s) => s.querySelector('[id^="shell-m-"]')?.id);

describe('Machines’ second area', () => {
  it('lists All machines, then each machine, the hub’s first and online before offline', () => {
    draw(undefined);
    expect(host.querySelector('aside.shell-side')?.getAttribute('aria-label')).toBe('Machines');
    const text = rows().map((r) => r.textContent ?? '');
    expect(text[0]).toContain('All machines');
    expect(text[0]).toContain('2/3');
    const order = machineOrder(state.machines);
    expect(text.slice(1).map((s) => s.split(/(?=\d+ agents?|offline)/)[0])).toEqual(order.map((m) => m.name));
    expect(text[order.findIndex((m) => !m.online) + 1]).toContain('offline');
    expect(rows()[0]?.getAttribute('aria-current')).toBeTruthy();
    expect(shown()).toHaveLength(3);
  });

  it('chooses a machine for the main area, and All machines shows every one again', () => {
    const go = draw(undefined);
    const at = machineOrder(state.machines).findIndex((m) => m.id === 'build') + 1;
    act(() => rows()[at]?.click());
    expect(go).toHaveBeenCalledWith('machines', 'build');
    draw('build', go);
    expect(shown()).toEqual(['shell-m-build']);
    expect(rows()[at]?.getAttribute('aria-current')).toBeTruthy();
    expect(rows()[0]?.getAttribute('aria-current')).toBeNull();
    expect([...host.querySelectorAll('.shell-crumb > *')].map((e) => e.textContent)).toEqual(['Machines', 'Build server']);
    act(() => rows()[0]?.click());
    expect(go).toHaveBeenLastCalledWith('machines');
  });

  it('shows every machine for a machine that is gone', () => {
    draw('gone');
    expect(shown()).toHaveLength(3);
  });
});
