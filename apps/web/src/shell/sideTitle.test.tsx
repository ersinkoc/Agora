// @vitest-environment jsdom
// t-4268 (the t-4232 gap audit, item 10; notes-199.md): the second area has no title that repeats the place while the icon bar names it
// under its icon; with icons only, the title names the place at once. The area keeps its name for a screen reader, and its fold button.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { demoAgents, demoMachines } from '../fixtures';
import { setLanguage } from '../i18n';
import type { PanelState } from '../layout/panels';
import type { HostActions } from '../layout/builtinPanels';
import type { MachineModel } from '../net/view';
import { saveBarVariant } from './nav';
import { PLACES } from './places';
import { Shell } from './Shell';
import type { PlaceProps } from './place';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  saveBarVariant('icons'); // the default since ADR-0024 Amendment D move 1
  localStorage.clear();
});

const state: PanelState = { fleet: demoAgents, machines: demoMachines as MachineModel[], approvals: [], attention: demoAgents.slice(0, 1), changed: [], messages: [], boards: [], projects: [], now: 0, link: 'live' };
const props = (place: PlaceProps['nav']['place']): PlaceProps => ({
  state, sources: {}, actions: { start: () => {} } as unknown as HostActions, nav: { place, item: undefined, go: () => {} },
  host: { workspace: () => null, panel: () => null, agentList: () => null },
});
const draw = (place: PlaceProps['nav']['place']) => act(() => root.render(<Shell places={PLACES} props={props(place)} start={null} end={null} onSide={() => {}} />));

describe('the second area’s head', () => {
  it('has no title beside the labelled icon bar, keeps its name and its fold button', () => {
    saveBarVariant('labels'); // the names under the icons, a choice since ADR-0024 Amendment D move 1
    for (const place of ['home', 'agents', 'board', 'chat', 'usage', 'machines', 'settings'] as const) {
      draw(place);
      const side = host.querySelector('aside.shell-side');
      expect(side, place).not.toBeNull();
      expect(side?.querySelector('.shell-side__head h2'), place).toBeNull();
      expect(side?.getAttribute('aria-label'), place).toBeTruthy();
      expect(side?.querySelector('.shell-side__head [data-side-fold]'), place).not.toBeNull();
    }
    // Agents keeps its one primary action in the head.
    draw('agents');
    expect(host.querySelector('.shell-side__head')?.textContent).toContain('Start an agent');
  });
  it('names the place in its title in a window under 640 px high, where the bar hides its labels', () => {
    const tall = window.innerHeight;
    Object.defineProperty(window, 'innerHeight', { configurable: true, value: 600 });
    try {
      draw('home');
      expect(host.querySelector('.shell-side__head h2')?.textContent).toBe('Home');
    } finally {
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: tall });
    }
  });
  it('names the place in its title when the icon bar shows icons only', () => {
    saveBarVariant('icons');
    draw('home');
    expect(host.querySelector('.shell-side__head h2')?.textContent).toBe('Home');
  });
});
