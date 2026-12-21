// @vitest-environment jsdom
// ADR-0024 Amendment D, move 2 (the maintainer's "evet", 2026-12-20): on Home the right sidebar opens as a quiet "Changes · Finished"
// column with no tab strip; the top bar's panel icon walks folded → the column → its subjects → folded, and a subject's rail button
// asks for the subjects. "Finished or failed" is in the column while it is drawn, and back in Home's Overview whenever it is not, so the
// group is never gone.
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

const agent = (id: string, over: Partial<AgentTileModel> = {}): AgentTileModel =>
  ({ id, name: `claude · ${id.slice(3)}`, accent: 'var(--agent-teal)', kind: 'claude', machine: 'laptop', machineId: 'n1', workspace: 'w', project: 'shop', state: 'working', preview: '', terminal: true, ...over });
const fleet = [agent('n1/a'), agent('n1/done', { state: 'finished', closed: true, exitCode: 0 }), agent('n1/bad', { state: 'finished', closed: true, exitCode: 1 })];

describe("Home's quiet right column", () => {
  let host: HTMLElement;
  let root: Root;
  beforeEach(() => {
    setLanguage('en');
    localStorage.clear();
    localStorage.setItem('agora.shell.place', 'home');
    Object.defineProperty(window, 'innerWidth', { configurable: true, value: 1600 });
    host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
  });
  afterEach(() => {
    act(() => root.unmount());
    host.remove();
    forgetLoaded();
    localStorage.clear();
  });
  const draw = () => act(() => root.render(<Console agents={fleet} machines={[]} approvals={[]} messages={[]} terminalFor={() => demoSource('x')}
    onOpen={() => {}} onResolve={() => {}} link="live" />));
  const side = () => document.querySelector('.shell-end') as HTMLElement;
  const quiet = () => document.querySelector('[data-home-quiet]');
  const panelIcon = () => document.querySelector('[data-sidebar-switch]') as HTMLButtonElement;
  const mainGroups = () => [...document.querySelectorAll('main .fleet-home-group__title')].map((h) => h.firstChild?.textContent ?? '');
  const go = (name: string) => act(() => { ([...document.querySelectorAll('nav.shell-bar button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent ?? '').startsWith(name)) as HTMLButtonElement).click(); });

  it('opens as the column, with Changes and the agents that finished or failed, and no tab strip', () => {
    draw();
    expect(side().getAttribute('data-open')).toBe('true');
    expect(quiet()).not.toBeNull();
    expect(side().querySelector('[role=tablist]')).toBeNull();
    expect(quiet()?.querySelector('[data-home-quiet-changes]')).not.toBeNull();
    const ended = quiet()?.querySelector('[data-home-quiet-ended]')?.textContent ?? '';
    expect(ended).toContain('Finished or failed');
    expect(ended).toContain('claude · done');
    expect(ended).toContain('claude · bad');
    expect(ended).toContain('Failed');
    // The main area leaves the group out while the column holds it (and does draw the Overview's other groups).
    expect(mainGroups()).toContain('Working');
    expect(mainGroups()).not.toContain('Finished or failed');
    expect(panelIcon().getAttribute('aria-label')).toBe('Show details');
    expect(panelIcon().getAttribute('aria-pressed')).toBe('false');
  });

  it("walks the panel icon: the column, then its subjects, then folded; the group comes back to the main area", () => {
    draw();
    act(() => panelIcon().click());
    expect(side().getAttribute('data-open')).toBe('true');
    expect(quiet()).toBeNull();
    expect(side().querySelector('[role=tablist]')).not.toBeNull();
    expect(panelIcon().getAttribute('aria-label')).toBe('Hide this panel');
    expect(panelIcon().getAttribute('aria-pressed')).toBe('true');
    expect(mainGroups()).toContain('Finished or failed');
    act(() => panelIcon().click());
    expect(side().getAttribute('data-open')).toBe('false');
    expect(mainGroups()).toContain('Finished or failed');
    act(() => panelIcon().click());
    expect(quiet()).not.toBeNull();
    expect(mainGroups()).not.toContain('Finished or failed');
  });

  it('opens a subject from the folded rail as the tabs, and keeps the tabs on every other place', () => {
    draw();
    act(() => panelIcon().click());
    act(() => panelIcon().click());
    act(() => (document.getElementById('rail-usage') ?? document.getElementById('rail-changes') as HTMLButtonElement).click());
    expect(side().getAttribute('data-open')).toBe('true');
    expect(quiet()).toBeNull();
    go('Agents');
    expect(quiet()).toBeNull();
    // Back on Home, it is the column again.
    go('Home');
    expect(quiet()).not.toBeNull();
  });
});
