// @vitest-environment jsdom
// t-5295: "Add a machine" on the Machines head folds and unfolds Home's join steps. While the window for new machines is open it starts
// unfolded, and the person's click still folds it: their choice wins once made.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { demoAgents, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { PLACES } from './places';
import { FleetEmpty } from '../components/FleetConsole';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.appendChild(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const pairingUi = (windowOpen: boolean) => ({ window: { open: windowOpen, closesAtMs: 600_000, pending: 0 }, cards: [], recent: [], offline: false, onAnswer: async () => ({}), onOpen: async () => true, onClose: async () => true });
const draw = (windowOpen: boolean) => {
  const Main = PLACES.find((p) => p.id === 'machines')?.Main;
  if (!Main) throw new Error('machines');
  const pairing = pairingUi(windowOpen);
  const state = { fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' } as unknown as PanelState;
  const props: PlaceProps = {
    state, sources: {}, actions: { openAgent: () => {}, pairing } as unknown as HostActions, nav: { place: 'machines', go: () => {} },
    host: { workspace: () => null, panel: () => null, agentList: () => null },
  };
  act(() => root.render(<Main {...props} />));
};
const button = () => [...host.querySelectorAll('button')].find((b) => b.textContent?.includes('Add a machine'));
const steps = () => host.querySelector('.shell-machines-add');
const click = () => act(() => button()?.click());

it('folds the join steps on a click while the window for new machines is open, and unfolds them again', () => {
  draw(true);
  expect(button()?.getAttribute('aria-expanded')).toBe('true');
  expect(steps()?.hasAttribute('hidden')).toBe(false);
  click();
  expect(button()?.getAttribute('aria-expanded')).toBe('false');
  expect(steps()?.hasAttribute('hidden')).toBe(true);
  click();
  expect(button()?.getAttribute('aria-expanded')).toBe('true');
  expect(steps()?.textContent).toContain('agora hub code');
});

it('unfolds them on a click when the window is closed, and folds them again', () => {
  draw(false);
  expect(button()?.getAttribute('aria-expanded')).toBe('false');
  click();
  expect(button()?.getAttribute('aria-expanded')).toBe('true');
  expect(steps()?.hasAttribute('hidden')).toBe(false);
  click();
  expect(button()?.getAttribute('aria-expanded')).toBe('false');
});

// Home's first run had the same toggle: with the window open its button could not fold the steps.
it('folds Home\'s first-run join steps on a click while the window for new machines is open', () => {
  act(() => root.render(<FleetEmpty kind="first-run" machines={demoMachines as MachineModel[]} pairing={pairingUi(true) as never} />));
  expect(button()?.getAttribute('aria-expanded')).toBe('true');
  click();
  expect(button()?.getAttribute('aria-expanded')).toBe('false');
  expect(host.querySelector('.fleet-empty__join')?.hasAttribute('hidden')).toBe(true);
  click();
  expect(button()?.getAttribute('aria-expanded')).toBe('true');
});
