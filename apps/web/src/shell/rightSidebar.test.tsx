// @vitest-environment jsdom
// t-3974 part 1 (the maintainer, 2026-12-07): the window shell keeps the old frame's right panel as a right sidebar, in a column of its
// own beside the main area: its rail of subjects (Needs you, Changes, Board, Team chat, Usage) with their keys, open or closed, and
// remembered.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { AgentTileModel } from '../model';
import { forgetLoaded } from '../layout/store';
import { demoSource } from '../terminal/source';
import { Console } from '../components/Console';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

const agent = (id: string, state: AgentTileModel['state'] = 'working'): AgentTileModel =>
  ({ id, name: `claude · ${id}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', state, preview: '', terminal: true });
const agents = [agent('n1/a', 'needs-you'), agent('n1/b')];

let host: HTMLElement;
let root: Root;
// A wide window, so the sidebar has room beside the panes' floor (t-4132; mainFloor.test.tsx covers a narrow one).
const wide = (w: number) => Object.defineProperty(window, 'innerWidth', { configurable: true, value: w });
beforeEach(() => {
  wide(1600);
  setLanguage('en');
  localStorage.clear();
  localStorage.setItem('agora.shell.place', 'agents');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  wide(1024);
  act(() => root.unmount());
  host.remove();
  forgetLoaded();
  localStorage.clear();
});

const draw = () => act(() => root.render(<Console agents={agents} machines={[]} approvals={[]} messages={[]} terminalFor={() => demoSource('x')}
  onOpen={() => {}} link="live" />));
const end = () => host.querySelector<HTMLElement>('.shell .shell-end');
const tabs = () => [...(end()?.querySelectorAll<HTMLElement>('[role="tab"]') ?? [])].map((b) => b.getAttribute('aria-label'));

describe('the right sidebar in the window shell (t-3974)', () => {
  it('is a column of the shell beside the main area, with its six subjects back (ADR-0024 Amendment C, 2026-12-19, t-11613)', () => {
    draw();
    const side = end();
    expect(side).not.toBeNull();
    // Its own column: a sibling of the main area, never inside it.
    expect(side?.parentElement?.classList.contains('shell')).toBe(true);
    expect(host.querySelector('main[data-place] .inspector')).toBeNull();
    expect(tabs()[0]).toMatch(/^Needs you/);
    // Changes, Projects, Team chat and Usage are beside every place again, as well as places of their own (the maintainer, t-11613).
    // Usage joins them once there is something to measure (none here).
    expect(tabs()).toEqual([expect.stringMatching(/^Needs you/), 'Changes', 'Projects', 'Team chat', 'Clipboard']);
    // Each subject on its old key, Alt+Shift+1 to 5 (Usage is 6).
    expect([...(side?.querySelectorAll('[role="tab"]') ?? [])].map((b) => b.getAttribute('aria-keyshortcuts'))).toEqual([1, 2, 3, 4, 5].map((n) => `Alt+Shift+${n}`));
  });

  it('opens on a subject, closes to its rail, and the window remembers which', () => {
    draw();
    const button = (label: string) => end()?.querySelector<HTMLButtonElement>(`button[aria-label="${label}"]`);
    // Open (jsdom has no matchMedia: as on a wide window).
    expect(end()?.dataset.open).toBe('true');
    expect(end()?.querySelector('#inspector-panel')).not.toBeNull();
    // Open: the subjects are a row of tabs under the title, in the panel, and no rail beside it (docs/ux/shell-chrome.md).
    expect(end()?.querySelector('#inspector-panel [role="tablist"]')?.getAttribute('aria-orientation')).toBe('horizontal');
    expect(end()?.querySelector('.rail')).toBeNull();
    act(() => button('Hide this panel')?.click());
    expect(end()?.dataset.open).toBe('false');
    expect(end()?.querySelector('#inspector-panel')).toBeNull();
    // Closed: the rail of the same subjects.
    const toggle = end()?.querySelector('.rail-frame > button[aria-expanded="false"]');
    expect(toggle).toBeTruthy();
    expect(toggle?.closest('[role="tablist"]')).toBeNull();
    expect(end()?.querySelector('.rail[role="tablist"]')?.getAttribute('aria-orientation')).toBe('vertical');
    expect(end()?.querySelectorAll('[role="tab"]').length).toBe(5);
    // Drawn again (a reload): still closed.
    act(() => root.unmount());
    root = createRoot(host);
    draw();
    expect(end()?.dataset.open).toBe('false');
    act(() => button('Show details')?.click());
    expect(end()?.dataset.open).toBe('true');
  });

  it('marks only Settings and folds the right sidebar until it is opened there', () => {
    draw();
    const settings = () => host.querySelector<HTMLButtonElement>('.shell-bar button[title="Settings"]');
    act(() => settings()?.click());
    expect([...host.querySelectorAll('.shell-bar [aria-current]')].map((item) => item.getAttribute('title'))).toEqual(['Settings']);
    expect(end()?.dataset.open).toBe('false');
    act(() => host.querySelector<HTMLButtonElement>('.shell-top [data-sidebar-switch]')?.click());
    expect(end()?.dataset.open).toBe('true');
    act(() => root.unmount());
    root = createRoot(host);
    draw();
    expect(end()?.dataset.open).toBe('true');
  });

  it('opens and closes from the top bar\'s switch, which is pressed while it is open', () => {
    draw();
    const sw = () => host.querySelector<HTMLButtonElement>('.shell-top [data-sidebar-switch]');
    expect(sw()?.getAttribute('aria-pressed')).toBe('true');
    act(() => sw()?.click());
    expect(end()?.dataset.open).toBe('false');
    expect(sw()?.getAttribute('aria-pressed')).toBe('false');
    act(() => sw()?.click());
    expect(end()?.dataset.open).toBe('true');
  });
});
