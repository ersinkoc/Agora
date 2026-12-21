// @vitest-environment jsdom
// The maintainer, 2026-12-07: the shell's second area was a fixed 288 px. It is dragged wider or narrower on its inner edge (the
// arrows, Home and End there too; a double-click goes back to 288 px), the width is remembered in this browser, and a button in its
// head folds it away while the icon bar stays (a click on the current place brings it back).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetLoaded } from '../layout/store';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';
import { forgetSideWidth, sideMax } from './nav';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent = (id: string): AgentTileModel =>
  ({ id, name: `claude · ${id}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state: 'working', preview: '', terminal: true });

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  forgetSideWidth();
  localStorage.setItem('agora.shell.place', 'board');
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
});

// One agent waits in its terminal, so Needs you has a second area too (t-5470: with nothing waiting it has none).
const draw = () => act(() => root.render(<Console agents={[agent('n1/a'), { ...agent('n1/b'), state: 'needs-you' }]} machines={[]} approvals={[]} messages={[]} terminalFor={() => demoSource('x')}
  onOpen={() => {}} link="live" />));
const wrap = () => host.querySelector<HTMLElement>('.shell-side-wrap');
const edge = () => wrap()?.querySelector<HTMLElement>('[role="separator"]');
const width = () => wrap()?.style.getPropertyValue('--shell-side-w');
const key = (k: string) => act(() => { edge()?.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true })); });

describe('the second area of the window shell', () => {
  it('starts at 288 px and is dragged on its inner edge, by keys too, within 220 px and its most', () => {
    draw();
    expect(width()).toBe('288px');
    expect(edge()?.getAttribute('aria-valuenow')).toBe('288');
    key('ArrowRight');
    expect(width()).toBe('304px');
    expect(localStorage.getItem('agora.shell.side.width')).toBe('304');
    key('End');
    // jsdom's window is 1024 px: the right sidebar folds to its rail, and the panes' floor (t-4132) stops the area at
    // 1024 - 52 (the bar, icons only by default) - 24 (Nightfall's canvas gaps, N2a) - 44 (the rail) - 480 = 424 px, before its own
    // 45 % (461 px).
    expect(sideMax()).toBe(461);
    expect(width()).toBe('424px');
    key('Home');
    expect(width()).toBe('220px');
    key('ArrowLeft');
    expect(width()).toBe('220px');
    act(() => { edge()?.dispatchEvent(new MouseEvent('dblclick', { bubbles: true })); });
    expect(width()).toBe('288px');
  });

  it('keeps the width this browser chose', () => {
    localStorage.setItem('agora.shell.side.width', '400');
    draw();
    expect(width()).toBe('400px');
    // A stored width out of range is not used.
    act(() => root.unmount());
    forgetSideWidth();
    localStorage.setItem('agora.shell.side.width', '9000');
    root = createRoot(host);
    draw();
    expect(width()).toBe('288px');
  });

  it('folds away from a button in its head, and the current place\'s icon brings it back', () => {
    localStorage.setItem('agora.shell.place', 'settings');
    draw();
    const fold = host.querySelector<HTMLButtonElement>('.shell-side__head [data-side-fold]');
    expect(fold?.getAttribute('aria-label')).toBe('Hide this panel');
    act(() => fold?.click());
    expect(wrap()).toBeNull();
    expect(host.querySelector('nav.shell-bar')).not.toBeNull();
    const here = host.querySelector<HTMLButtonElement>('nav.shell-bar button[aria-current="page"]');
    expect(here?.getAttribute('aria-expanded')).toBe('false');
    act(() => here?.click());
    expect(wrap()).not.toBeNull();
  });

  it('names Start an agent in a label it can hide when the area is narrow, with the name kept as its tooltip', () => {
    localStorage.setItem('agora.shell.place', 'agents');
    act(() => root.render(<Console agents={[agent('n1/a')]} machines={[]} approvals={[]} messages={[]} terminalFor={() => demoSource('x')}
      onOpen={() => {}} onStart={() => {}} link="live" />));
    const start = host.querySelector<HTMLButtonElement>('.shell-side__head button[title="Start an agent"]');
    expect(start?.querySelector('[data-label]')?.textContent).toBe('Start an agent');
    expect(start?.parentElement?.querySelector('[data-side-fold]')).not.toBeNull();
  });

  it('has the fold button in every place\'s head', () => {
    for (const place of ['home', 'needs', 'agents', 'board', 'chat', 'usage', 'settings']) {
      localStorage.setItem('agora.shell.place', place);
      draw();
      expect(host.querySelector('.shell-side__head [data-side-fold]'), place).not.toBeNull();
      act(() => root.unmount());
      root = createRoot(host);
    }
  });
});
