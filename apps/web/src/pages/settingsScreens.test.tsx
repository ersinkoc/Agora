// @vitest-environment jsdom
// t-5516 step 6 (docs/reviews/2026-12-09-settings-audit.md §A): without the shell (a phone) Settings is the same sections and groups as
// the desktop's place: a list, then one screen per section with Back to the list; old anchors land on the section that holds them now.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { SettingsHost } from '../shell/place';
import { DEFAULT_PREFS, setTerminalPrefs } from '../terminal/prefs';
import { SettingsScreens, settingsScreen } from './SettingsScreens';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  localStorage.clear();
  setLanguage('en');
  setTerminalPrefs(DEFAULT_PREFS);
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setTerminalPrefs(DEFAULT_PREFS);
});

const signedIn: SettingsHost = { reach: { hub: true, agents: true, shared: false }, waiting: 2, draw: (section) => <p data-drawn={section}>{section}</p> };
const alone: SettingsHost = { reach: { hub: false, agents: false, shared: false }, waiting: 0, draw: () => null };

describe('settingsScreen', () => {
  it('opens the list, a section with its row, an old anchor’s section, or the Machines page', () => {
    expect(settingsScreen('', signedIn)).toEqual({ list: true });
    expect(settingsScreen('terminal', signedIn)).toEqual({ section: 'terminal' });
    expect(settingsScreen('terminal/terminal-history', signedIn)).toEqual({ section: 'terminal', row: 'terminal-history' });
    expect(settingsScreen('passkeys', signedIn)).toEqual({ section: 'sign-in' });
    expect(settingsScreen('sounds', signedIn)).toEqual({ section: 'notifications' });
    expect(settingsScreen('machines', signedIn)).toEqual({ place: 'machines' });
    // A section this window does not offer, or a word Settings does not know, opens the list.
    expect(settingsScreen('sign-in', alone)).toEqual({ list: true });
    expect(settingsScreen('nothing', signedIn)).toEqual({ list: true });
  });
});

describe('a place Settings points at (t-11050)', () => {
  const draw = (path: string) => { act(() => root.render(<SettingsScreens path={path} host={signedIn} go={vi.fn()} />)); };
  afterEach(() => { window.location.hash = ''; });
  it('takes the Flows row to the phone’s board screen, not a blank page', () => {
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: true, media: q, addEventListener: () => {}, removeEventListener: () => {} }));
    try {
      draw('flows');
      expect(window.location.hash).toBe('#/board');
    } finally { vi.unstubAllGlobals(); }
  });
  it('takes it to the window when there is no phone', () => {
    window.location.hash = '#/device/flows';
    vi.stubGlobal('matchMedia', (q: string) => ({ matches: false, media: q, addEventListener: () => {}, removeEventListener: () => {} }));
    try {
      draw('flows');
      expect(window.location.hash).toBe('#/');
    } finally { vi.unstubAllGlobals(); }
  });
});

describe('Settings without the shell', () => {
  const draw = (path: string, h = signedIn, go = vi.fn()) => { act(() => root.render(<SettingsScreens path={path} host={h} go={go} />)); return go; };
  const rows = () => [...host.querySelectorAll<HTMLAnchorElement>('nav a.kit-row')].map((a) => [a.querySelector('.kit-row__label')?.textContent, a.getAttribute('href')]);

  it('lists the groups and their sections, the ones this window offers', () => {
    draw('');
    expect([...host.querySelectorAll('.set-screens__title')].map((h) => h.textContent))
      .toEqual([t('shell-settings-group-window'), t('shell-settings-group-agents'), t('shell-settings-group-security')]);
    expect(rows()).toEqual([
      [t('shell-settings-appearance'), '#/device/appearance'],
      [t('shell-settings-notifications'), '#/device/notifications'],
      [t('shell-settings-terminal'), '#/device/terminal'],
      [t('shell-settings-keyboard'), '#/device/keyboard'],
      [t('shell-settings-agents'), '#/device/agents'],
      [t('shell-settings-helpers'), '#/device/helpers'],
      [t('shell-settings-plugins'), '#/device/plugins'],
      [t('shell-settings-sign-in'), '#/device/sign-in'],
      [t('shell-settings-devices'), '#/device/devices'],
      [t('shell-settings-about'), '#/device/about'],
      [t('shell-settings-advanced'), '#/device/advanced'],
    ]);
    // The waiting devices are counted on their row.
    expect(host.querySelector('a[href="#/device/devices"]')?.textContent).toContain(t('shell-settings-waiting', { count: 2 }));
    // The old page's strip of links is gone: one list, no second Settings.
    expect(host.querySelector('.set-nav__links')).toBeNull();
  });

  it('finds a setting and opens its section on that row', () => {
    const go = draw('');
    const input = host.querySelector<HTMLInputElement>('input[data-settings-find]')!;
    act(() => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, 'history');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    act(() => { host.querySelector<HTMLButtonElement>('.settings-find-results button')!.click(); });
    expect(go).toHaveBeenCalledWith('#/device/terminal/terminal-history');
  });

  it('opens a section as its own screen, Back leading to the list', () => {
    const go = draw('terminal');
    expect(host.querySelector('[data-settings-section]')?.getAttribute('data-settings-section')).toBe('terminal');
    expect(host.querySelector('h1')?.textContent).toBe(t('shell-settings-terminal'));
    expect(host.querySelector('#settings-terminal')).not.toBeNull();
    const back = [...host.querySelectorAll('button')].find((b) => b.textContent === t('settings-title'))!;
    act(() => back.click());
    expect(go).toHaveBeenCalledWith('#/device');
  });

  it('draws the window’s sections through its host, an old anchor on the section that holds it', () => {
    draw('passkeys');
    expect(host.querySelector('[data-drawn]')?.getAttribute('data-drawn')).toBe('sign-in');
    expect(host.querySelector('h1')?.textContent).toBe(t('shell-settings-sign-in'));
  });

  it('opens a row folded under More and marks it', () => {
    draw('terminal/terminal-history');
    const more = host.querySelector<HTMLDetailsElement>('details[data-settings-more]')!;
    expect(more.open).toBe(true);
    expect(host.querySelector('[data-setting-row="terminal-history"]')?.closest('.kit-setting')?.hasAttribute('data-setting-revealed')).toBe(true);
  });
});
