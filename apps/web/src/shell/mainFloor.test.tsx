// @vitest-environment jsdom
// t-4132 (agent-191, 2026-12-07, after white/agent-85's WebView2 check: at 150 % in a 1200 px window the second area at 45 % and the
// open right sidebar left the panes about 200 px): the main area keeps at least 480 CSS px. While it would not, the right sidebar folds
// to its rail by itself and the rail says why; it opens again by itself once there is room, and the second area's drag stops at the
// width that keeps the floor beside the rail.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetLoaded } from '../layout/store';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';
import { MAIN_MIN, RAIL_PX, barWidth, endFits, forgetSideWidth, shownSideWidth, sideCap, sideMax } from './nav';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

describe('the main area\'s floor', () => {
  it('folds the right sidebar in a 1200 px window at 150 % (800 CSS px), and caps the second area so the panes keep 480', () => {
    const bar = barWidth('labels', 553); // a short window: the icons-only bar
    expect(bar).toBe(52);
    const side = shownSideWidth(560, sideMax(800)); // dragged to its widest: 45 %
    expect(side).toBe(360);
    expect(endFits(800, bar, side, 320)).toBe(false);
    const cap = sideCap(800, bar, RAIL_PX);
    expect(cap).toBe(224);
    expect(800 - bar - cap - RAIL_PX).toBe(MAIN_MIN);
  });

  it('leaves a 1440 px window as it was: the sidebar open, the second area up to 560 px', () => {
    expect(barWidth('labels', 900)).toBe(76);
    expect(endFits(1440, 76, 288, 320)).toBe(true);
    expect(sideCap(1440, 76, 320)).toBe(560);
  });

  it('never caps the second area under 220 px, however narrow the window', () => {
    expect(sideCap(700, 52, RAIL_PX)).toBe(220);
    expect(shownSideWidth(400, 100)).toBe(220);
  });
});

const agent = (id: string): AgentTileModel =>
  ({ id, name: `claude · ${id}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'working', preview: '', terminal: true });

let host: HTMLElement;
let root: Root;
const resize = (width: number, height = 900) => act(() => {
  Object.defineProperty(window, 'innerWidth', { configurable: true, value: width });
  Object.defineProperty(window, 'innerHeight', { configurable: true, value: height });
  window.dispatchEvent(new Event('resize'));
});
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  forgetSideWidth();
  localStorage.setItem('agora.shell.place', 'agents');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  forgetLoaded();
  forgetSideWidth();
  localStorage.clear();
  resize(1024, 768);
});

const draw = () => act(() => root.render(<Console agents={[agent('n1/a')]} machines={[]} approvals={[]} messages={[]} terminalFor={() => demoSource('x')}
  onOpen={() => {}} link="live" />));
const end = () => host.querySelector<HTMLElement>('.shell .shell-end');
const railOpen = () => end()?.querySelector<HTMLButtonElement>('.rail-frame > button[aria-expanded]');

describe('the right sidebar and the main area\'s floor (t-4132)', () => {
  it('folds to its rail by itself in a narrow window, says why, and opens again by itself with room', () => {
    resize(1600);
    draw();
    expect(end()?.dataset.open).toBe('true');
    resize(1000);
    expect(end()?.dataset.open).toBe('false');
    const note = t('shell-sidebar-folded-for-room');
    expect(railOpen()?.dataset.tip).toContain(note);
    expect(railOpen()?.getAttribute('aria-description')).toBe(note);
    resize(1600);
    expect(end()?.dataset.open).toBe('true');
  });

  it('stays folded once the person folded it, even with room', () => {
    resize(1600);
    draw();
    act(() => host.querySelector<HTMLButtonElement>('[data-sidebar-switch]')?.click());
    expect(end()?.dataset.open).toBe('false');
    expect(railOpen()?.dataset.tip).not.toContain(t('shell-sidebar-folded-for-room'));
    resize(1900);
    expect(end()?.dataset.open).toBe('false');
  });

  it('opens when the person asks, also without room for the floor', () => {
    resize(1000);
    draw();
    expect(end()?.dataset.open).toBe('false');
    act(() => railOpen()?.click());
    expect(end()?.dataset.open).toBe('true');
  });

  it('stops the second area at the width that keeps the floor beside the rail', () => {
    localStorage.setItem('agora.shell.side.width', '560');
    resize(1000);
    draw();
    // 1000 px: the bar 52 (icons only, the default from Amendment D move 1), Nightfall's canvas gaps 24 (N2a), the rail 44:
    // 1000 - 52 - 24 - 44 - 480 = 400, under the area's own 45 % (450).
    const edge = host.querySelector<HTMLElement>('.shell-side__edge [role="separator"]');
    expect(edge?.getAttribute('aria-valuemax')).toBe('400');
    expect(host.querySelector<HTMLElement>('.shell-side-wrap')?.style.getPropertyValue('--shell-side-w')).toBe('400px');
  });

  it('gives a window drawn flat (Classic, High contrast) the room it had: no canvas gaps', () => {
    document.documentElement.dataset.layout = 'flat';
    try {
      localStorage.setItem('agora.shell.side.width', '560');
      resize(1000);
      draw();
      expect(host.querySelector<HTMLElement>('.shell-side__edge [role="separator"]')?.getAttribute('aria-valuemax')).toBe('424');
    } finally { delete document.documentElement.dataset.layout; }
  });
  it('measures the frame again when a theme changes the layout, with nothing else drawn', async () => {
    localStorage.setItem('agora.shell.side.width', '560');
    resize(1000);
    draw();
    const max = () => host.querySelector<HTMLElement>('.shell-side__edge [role="separator"]')?.getAttribute('aria-valuemax');
    expect(max()).toBe('400');
    try {
      await act(async () => { document.documentElement.dataset.layout = 'flat'; await Promise.resolve(); });
      expect(max()).toBe('424');
    } finally { await act(async () => { delete document.documentElement.dataset.layout; await Promise.resolve(); }); }
    expect(max()).toBe('400');
  });
});
