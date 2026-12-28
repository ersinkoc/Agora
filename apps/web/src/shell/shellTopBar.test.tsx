// @vitest-environment jsdom
// t-3974 (2), the maintainer: the window shell's top bar keeps the theme picker and Tools ▾ the old title bar had at its right, the search
// in the centre. t-4268 (the t-4232 gap audit): the map, Settings and Machines are places in the icon bar, so the top bar no longer
// repeats them, and Preview and Layout are rows of More (⋯), which is always there; below a width Tools and the theme fold into More too.
// A tool opens as a pane beside the focused agent, and the panes are the Agents place, so choosing one goes there.
// The whole window (demo data, no hub) with the shell on.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../App';
import { demoData } from '../demoData';
import { setLanguage, t } from '../i18n';


(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  vi.setSystemTime(1_000_000);
  localStorage.clear();
  // jsdom draws nothing, so it has no scrollIntoView (the window scrolls a newly opened pane into view), matchMedia (a terminal pane's
  // xterm watches the pixel ratio with it) nor ResizeObserver (the terminal fits its pane): a wide desktop window.
  Element.prototype.scrollIntoView = () => undefined;
  vi.stubGlobal('ResizeObserver', class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal('matchMedia', (q: string) => ({ matches: q.includes('min-width'), media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {} }));
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  window.location.hash = '';
  localStorage.clear();
});

const wait = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const top = () => document.querySelector('header.shell-top') as HTMLElement;
const place = () => document.querySelector('main[data-place]')?.getAttribute('data-place');
const menuItems = () => [...document.querySelectorAll<HTMLElement>('[role=menu] [role^=menuitem]')];
const more = () => top().querySelector(`.shell-top__more [aria-label="${t('shell-top-more')}"]`) as HTMLButtonElement;
// ADR-0024 Amendment D move 3: Tools is a row of More, its tools a menu of its own (the last one open).
const lastMenuItems = () => [...([...document.querySelectorAll<HTMLElement>('[role=menu]')].at(-1)?.querySelectorAll<HTMLElement>('[role^=menuitem][data-label]') ?? [])]; // not its Back row
const openTools = () => {
  act(() => { more().click(); });
  act(() => { menuItems().find((x) => x.dataset.label === t('layout-tools'))?.click(); });
};

describe('the shell\'s top bar (t-3974)', () => {
  it('keeps quiet icons after the centred search, and Preview, Layout, Tools and the theme in More (t-4268, Amendment D move 3)', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    // More only offers Preview once the demo's lazy import has supplied its state.
    await act(async () => { await vi.waitFor(() => expect(demoData()?.demoPreviewState).toBeDefined()); });
    expect(place()).toBe('home');
    expect(top().querySelector('.shell-top__search')?.textContent).toContain(t('ide-command'));
    // Before move 3: Tools ▾ and the theme button sat here, at widths where they fit.
    expect(top().querySelector('.shell-top__wide')).toBeNull();
    expect([...top().querySelectorAll('button')].map((b) => b.textContent)).not.toContain(t('layout-tools'));
    expect(top().querySelector(`[aria-label="${t('theme-chooser-open')}"]`)).toBeNull();
    for (const label of ['layout-menu', 'map-link', 'settings-link', 'machines-link']) {
      expect(top().querySelector(`.shell-top__end [aria-label="${t(label)}"]`), label).toBeNull();
    }
    act(() => { more().click(); });
    // The demo has a preview, so Preview leads.
    expect(menuItems().map((x) => x.textContent)).toEqual(['preview-panel', 'layout-menu', 'layout-tools', 'theme-chooser-open'].map((k) => t(k)));
  });

  it('lists the tools as the old frame does, and one chosen from Home opens beside the agent in the Agents place', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(0);
    openTools();
    const labels = lastMenuItems().map((x) => x.textContent);
    expect(labels.slice(0, 4)).toEqual([t('palette-open-terminal'), t('palette-open-changes'), t('palette-open-files'), t('palette-open-manager')]);
    const panes = document.querySelectorAll('[data-pane-label]').length;
    act(() => { lastMenuItems()[1]?.click(); });
    await wait(0);
    expect(place()).toBe('agents');
    expect(document.querySelectorAll('[data-pane-label]').length).toBeGreaterThan(panes);
  });

  it('opens the theme chooser from the top bar\'s More', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(0);
    act(() => { more().click(); });
    act(() => { menuItems().find((x) => x.dataset.label === t('theme-chooser-open'))?.click(); });
    await wait(0);
    expect(document.querySelector('[data-theme-chooser]')?.textContent).toContain(t('theme-chooser-title'));
  });
  it('leaves Office, Settings and Machines to the icon bar, which goes there and marks the one open (t-4268)', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(0);
    for (const [name, at] of [['Settings', 'settings'], ['Machines', 'machines'], ['Office', 'office']] as const) {
      const icon = () => document.querySelector('nav.shell-bar')?.querySelector<HTMLButtonElement>(`button[title="${name}"]`) as HTMLButtonElement;
      act(() => { icon().click(); });
      await wait(0);
      expect(place(), name).toBe(at);
      expect(icon().getAttribute('aria-current'), name).toBe('page');
    }
    act(() => { more().click(); });
    for (const label of ['map-link', 'settings-link', 'machines-link']) expect(menuItems().map((x) => x.textContent), label).not.toContain(t(label));
  });
  it('draws the one menu\'s icons in More and Tools (t-3977), and Reset layout in the danger colour', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(0);
    act(() => { more().click(); });
    expect(menuItems().every((x) => x.querySelector('[data-menu-icon] svg'))).toBe(true);
    act(() => { menuItems().find((x) => x.dataset.label === t('layout-menu'))?.click(); });
    expect(menuItems().find((x) => x.dataset.label === t('layout-reset'))?.hasAttribute('data-danger')).toBe(true);
    act(() => { (document.activeElement as HTMLElement).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    act(() => { (document.activeElement as HTMLElement).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    openTools();
    expect(lastMenuItems().slice(0, 4).every((x) => x.querySelector('[data-menu-icon] svg'))).toBe(true);
  });
});
