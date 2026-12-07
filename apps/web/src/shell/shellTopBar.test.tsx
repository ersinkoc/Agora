// @vitest-environment jsdom
// t-3974 (2), the maintainer: the window shell's top bar keeps everything the old title bar had at its right (Preview, Tools ▾, Layout,
// Choose theme, the map, Settings, Machines, Lock), the search in the centre; below a width the right side folds into More (⋯), which
// offers the same. A tool opens as a pane beside the focused agent, and the panes are the Agents place, so choosing one goes there.
// The whole window (demo data, no hub) with the shell on.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../App';
import { setLanguage, t } from '../i18n';

vi.mock('./nav', async (original) => ({ ...(await original<typeof import('./nav')>()), useShellOn: () => true }));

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
const tools = () => [...top().querySelectorAll('button')].find((b) => b.textContent === t('layout-tools')) as HTMLButtonElement | undefined;
const menuItems = () => [...document.querySelectorAll<HTMLElement>('[role=menu] [role^=menuitem]')];

describe('the shell\'s top bar (t-3974)', () => {
  it('has the old title bar\'s right side after the centred search, and More with the same', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(0);
    expect(place()).toBe('home');
    expect(top().querySelector('.shell-top__search')?.textContent).toContain(t('ide-command'));
    const wide = top().querySelector('.shell-top__wide') as HTMLElement;
    expect(tools()?.closest('.shell-top__wide')).toBe(wide);
    expect(tools()?.getAttribute('aria-haspopup')).toBe('menu');
    for (const label of ['layout-menu', 'theme-chooser-open', 'map-link', 'settings-link', 'machines-link']) {
      expect(wide.querySelector(`[aria-label="${t(label)}"]`), label).not.toBeNull();
    }
    const more = top().querySelector(`.shell-top__more [aria-label="${t('shell-top-more')}"]`) as HTMLButtonElement;
    act(() => { more.click(); });
    // The demo has a preview, so Preview leads, as its chip does.
    expect(wide.textContent).toContain(t('preview-panel'));
    expect(menuItems().map((x) => x.textContent)).toEqual(['preview-panel', 'layout-tools', 'layout-menu', 'theme-chooser-open', 'map-link', 'settings-link', 'machines-link'].map((k) => t(k)));
  });

  it('opens the theme chooser from More, on the current scheme', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(0);
    act(() => { (top().querySelector(`.shell-top__more [aria-label="${t('shell-top-more')}"]`) as HTMLButtonElement).click(); });
    act(() => { menuItems().find((x) => x.textContent === t('theme-chooser-open'))?.click(); });
    await wait(0);
    expect(document.querySelector('[data-theme-chooser]')?.textContent).toContain(t('theme-chooser-title'));
  });

  it('lists the tools as the old frame does, and one chosen from Home opens beside the agent in the Agents place', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(0);
    act(() => { tools()?.click(); });
    const labels = menuItems().map((x) => x.textContent);
    expect(labels.slice(0, 4)).toEqual([t('palette-open-terminal'), t('palette-open-changes'), t('palette-open-files'), t('palette-open-manager')]);
    const panes = document.querySelectorAll('[data-pane-label]').length;
    act(() => { menuItems()[1]?.click(); });
    await wait(0);
    expect(place()).toBe('agents');
    expect(document.querySelectorAll('[data-pane-label]').length).toBeGreaterThan(panes);
  });

  it('opens the theme chooser from the top bar', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(0);
    act(() => { (top().querySelector(`button[aria-label="${t('theme-chooser-open')}"]`) as HTMLButtonElement).click(); });
    await wait(0);
    expect(document.querySelector('[data-theme-chooser]')?.textContent).toContain(t('theme-chooser-title'));
  });
  it('goes to the shell\'s own Office, Settings and Machines places, from the bar and from More, and marks the one open', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(0);
    const wide = () => top().querySelector('.shell-top__wide') as HTMLElement;
    for (const [label, at] of [['settings-link', 'settings'], ['machines-link', 'machines'], ['map-link', 'office']] as const) {
      act(() => { (wide().querySelector(`[aria-label="${t(label)}"]`) as HTMLElement).click(); });
      await wait(0);
      expect(place(), label).toBe(at);
      expect(window.location.hash, label).toBe('#/');
      expect(wide().querySelector(`[aria-label="${t(label)}"]`)?.getAttribute('aria-current'), label).toBe('page');
    }
    for (const [label, at] of [['settings-link', 'settings'], ['machines-link', 'machines'], ['map-link', 'office']] as const) {
      act(() => { (top().querySelector(`.shell-top__more [aria-label="${t('shell-top-more')}"]`) as HTMLButtonElement).click(); });
      act(() => { menuItems().find((x) => x.textContent === t(label))?.click(); });
      await wait(0);
      expect(place(), `More: ${label}`).toBe(at);
    }
  });
  it('draws the one menu\'s icons in More and Tools (t-3977), and Reset layout in the danger colour', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(0);
    act(() => { (top().querySelector(`.shell-top__more [aria-label="${t('shell-top-more')}"]`) as HTMLButtonElement).click(); });
    expect(menuItems().every((x) => x.querySelector('[data-menu-icon] svg'))).toBe(true);
    act(() => { menuItems().find((x) => x.dataset.label === t('layout-menu'))?.click(); });
    expect(menuItems().find((x) => x.dataset.label === t('layout-reset'))?.hasAttribute('data-danger')).toBe(true);
    act(() => { (document.activeElement as HTMLElement).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    act(() => { (document.activeElement as HTMLElement).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })); });
    act(() => { tools()?.click(); });
    expect(menuItems().slice(0, 4).every((x) => x.querySelector('[data-menu-icon] svg'))).toBe(true);
  });
});
