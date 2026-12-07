// @vitest-environment jsdom
// t-4149 (docs/ux/shell-chrome.md "Loading"): while the window waits for its first word from the hub and knows no machine or agent yet,
// Agents shows the list's and the pane's shape in grey, and only after 300 ms, so a fast load never flashes it. Until then the list does
// not say "no machines" (it does not know yet), and once anything is known the real list and panes are drawn.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { demoAgents, demoMachines } from '../fixtures';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { PLACES } from './places';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { vi.useFakeTimers(); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); vi.useRealTimers(); });

const waiting = (over: Partial<PanelState> = {}): PanelState => ({
  fleet: [], machines: [], approvals: [], attention: [], changed: [], messages: [], boards: [], projects: [], now: 0, link: 'connecting', ...over,
});
const agents = PLACES.find((p) => p.id === 'agents');
const draw = (state: PanelState) => {
  if (!agents?.Main || !agents.Second) throw new Error('no agents place');
  const { Second, Main } = agents;
  const props: PlaceProps = {
    state, sources: {}, actions: {} as HostActions, nav: { place: 'agents', go: () => {} },
    host: { workspace: () => <div data-test-panes="" />, panel: () => null, agentList: () => <div data-test-list="" /> },
  };
  act(() => root.render(<><aside><Second {...props} /></aside><main><Main {...props} /></main></>));
};
const grey = (where: 'list' | 'pane') => host.querySelector(`[data-loading="${where}"]`);

describe('Agents while the window waits for the hub (t-4149)', () => {
  it('shows nothing for the first 300 ms, then the list and the pane in grey', () => {
    draw(waiting());
    expect(grey('list')?.querySelector('.skeleton')).toBeNull();
    expect(grey('pane')?.querySelector('.skeleton')).toBeNull();
    expect(host.querySelector('[data-test-list], [data-test-panes]')).toBeNull();
    act(() => { vi.advanceTimersByTime(299); });
    expect(host.querySelector('.skeleton')).toBeNull();
    act(() => { vi.advanceTimersByTime(1); });
    expect(grey('list')?.querySelectorAll('.skeleton').length).toBeGreaterThan(3);
    expect(grey('pane')?.querySelectorAll('.skeleton').length).toBeGreaterThan(1);
    // Said once, in words, for a screen reader; the grey shapes are hidden from it.
    expect(grey('list')?.getAttribute('aria-busy')).toBe('true');
    expect(grey('list')?.textContent).toBe(t('fleet-loading'));
    expect(grey('pane')?.getAttribute('aria-hidden')).toBe('true');
  });

  it('draws the real list and panes as soon as the hub answers or anything is known', () => {
    for (const state of [waiting({ link: 'live' }), waiting({ link: 'offline' }), waiting({ machines: demoMachines as MachineModel[] }), waiting({ fleet: demoAgents.slice(0, 1) })]) {
      draw(state);
      act(() => { vi.advanceTimersByTime(400); });
      expect(host.querySelector('[data-loading]')).toBeNull();
      expect(host.querySelector('[data-test-list]')).not.toBeNull();
      expect(host.querySelector('[data-test-panes]')).not.toBeNull();
    }
  });
});
