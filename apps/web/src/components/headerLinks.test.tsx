// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
import { isMachinesHash, isSettingsHash, settingsSectionOf } from '../net/paletteExtras';
import type { MachineModel } from '../net/view';
import { DevicePage } from '../pages/DevicePage';
import { SettingsSheet } from '../pages/SettingsScreens';
import type { SettingsHost } from '../shell/place';
import type { SettingsSection } from '../shell/places/settings/sections';
import { demoSource } from '../terminal/source';
import { Console } from './Console';
import { HeaderLinks } from './HeaderLinks';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); window.location.hash = ''; host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const link = (name: string) => host.querySelector<HTMLAnchorElement>(`a[aria-label="${name}"]`);

describe('Settings and Machines icons in the title bar', () => {
  it('are two links with a name and a tooltip, in English and in Turkish', () => {
    act(() => root.render(<HeaderLinks />));
    const s = link('Settings');
    const m = link('Machines');
    expect(s?.getAttribute('href')).toBe('#/device');
    expect(m?.getAttribute('href')).toBe('#/machines');
    expect(s?.getAttribute('title')).toBe('Settings');
    expect(s?.querySelector('svg')).not.toBeNull();
    expect(s?.textContent).toBe(''); // an icon, no visible text
    setLanguage('tr');
    act(() => root.render(<HeaderLinks hash="" />));
    expect(link('Ayarlar')?.getAttribute('title')).toBe('Ayarlar');
    expect(link('Makineler')).not.toBeNull();
  });

  it('mark the page that is open, and follow the address', () => {
    act(() => root.render(<HeaderLinks />));
    expect(link('Settings')?.getAttribute('aria-current')).toBeNull();
    act(() => { window.location.hash = '#/device/passkeys'; window.dispatchEvent(new HashChangeEvent('hashchange')); });
    expect(link('Settings')?.getAttribute('aria-current')).toBe('page');
    expect(link('Machines')?.getAttribute('aria-current')).toBeNull();
    act(() => { window.location.hash = '#/machines/laptop'; window.dispatchEvent(new HashChangeEvent('hashchange')); });
    expect(link('Machines')?.getAttribute('aria-current')).toBe('page');
    expect(link('Settings')?.getAttribute('aria-current')).toBeNull();
  });

  it('are reachable by keyboard (links, in tab order)', () => {
    act(() => root.render(<HeaderLinks />));
    for (const a of host.querySelectorAll('a')) expect(a.getAttribute('tabindex')).toBeNull();
  });

  it('sit together in the shell bar while Lock stays in the title bar', () => {
    const props = { agents: [], machines: [], approvals: [], messages: [], terminalFor: () => demoSource('x'), onOpen: () => {}, onResolve: () => {}, link: 'live' as const };
    const html = renderToStaticMarkup(<Console {...props} onLock={() => {}} />);
    const start = html.indexOf('<nav class="shell-bar"');
    expect(start).toBeGreaterThan(-1);
    const bar = html.slice(start, html.indexOf('</nav>', start));
    expect(bar).toContain('title="Settings"');
    expect(bar).toContain('title="Machines"');
    expect(bar).not.toContain('aria-label="Lock"');
    expect(html).toContain('aria-label="Lock"'); // a quiet icon since ADR-0024 Amendment D decision 4, its word its name
    expect(html).not.toContain('>This device<');
  });
});

describe('the map button in the title bar', () => {
  const props = { agents: [], machines: [], approvals: [], messages: [], terminalFor: () => demoSource('x'), onOpen: () => {}, onResolve: () => {}, link: 'live' as const };

  it('opens the map on its 3D Office from the window, named in English and in Turkish', async () => {
    try { localStorage.clear(); } catch { /* none here */ }
    await act(async () => { root.render(<><HeaderLinks /><Console {...props} /></>); });
    const place = host.querySelector<HTMLButtonElement>('nav.shell-bar button[title="Office"]');
    await act(async () => { place?.click(); });
    expect(host.querySelector('main[data-place="office"] [data-office-views] button[aria-checked="true"]')?.textContent).toBe('3D');
    await act(async () => { host.querySelector<HTMLButtonElement>('nav.shell-bar button[title="Agents"]')?.click(); });
    const map = host.querySelector<HTMLButtonElement>('button[aria-label="Map"]');
    expect(map?.getAttribute('title')).toBe('Map');
    expect(map?.querySelector('svg')).not.toBeNull();
    // Negative control: no map before the click.
    expect(host.querySelector('[data-office-views] button[aria-checked="true"]')?.textContent).not.toBe('3D');
    await act(async () => { map?.click(); });
    const office = [...host.querySelectorAll<HTMLButtonElement>('[data-office-views] button[aria-checked]')].find((x) => x.textContent === '3D');
    expect(office?.getAttribute('aria-checked')).toBe('true');
    // Over the whole window (t-634 F2), until "Back to the window" or Esc; the map stays in its pane.
    expect(host.querySelector('.map-window')).not.toBeNull();
    await act(async () => { window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })); });
    expect(host.querySelector('.map-window')).toBeNull();
    expect([...host.querySelectorAll<HTMLButtonElement>('[data-office-views] button[aria-checked]')].some((x) => x.textContent === '3D')).toBe(true);
    const flat = host.querySelectorAll<HTMLButtonElement>('[data-office-views] [role=radio]')[2];
    await act(async () => { flat?.click(); });
    expect(localStorage.getItem('agora.office.view.desktop')).toBe('map');
    await act(async () => { map?.click(); });
    expect(host.querySelector('[data-office-views] [aria-checked="true"]')?.textContent).toBe('3D');
    expect(localStorage.getItem('agora.office.view.desktop')).toBe('map');
    const back = [...host.querySelectorAll<HTMLButtonElement>('button')].find((x) => x.textContent?.includes('Back to the window'));
    await act(async () => { back?.click(); });
    expect(host.querySelector('.map-window')).toBeNull();
    setLanguage('tr');
    act(() => root.render(<HeaderLinks hash="" />));
    expect(host.querySelector('button[aria-label="Harita"]')).not.toBeNull();
  });

  it('is not offered on a phone, which has no panes for the map', () => {
    const was = window.matchMedia;
    window.matchMedia = ((q: string) => ({ matches: true, media: q, addEventListener: () => {}, removeEventListener: () => {} })) as unknown as typeof window.matchMedia;
    try {
      act(() => root.render(<HeaderLinks />));
      expect(host.querySelector('button[aria-label="Map"]')).toBeNull();
      expect(link('Settings')).not.toBeNull();
    } finally { window.matchMedia = was; }
  });

  it('from another page goes back to the window first', () => {
    window.location.hash = '#/machines';
    act(() => root.render(<HeaderLinks />));
    act(() => host.querySelector<HTMLButtonElement>('button[aria-label="Map"]')?.click());
    expect(window.location.hash).toBe('#/');
  });
});

describe('routes', () => {
  it('keep #/device and #/machines and add sections', () => {
    expect(isSettingsHash('#/device')).toBe(true);
    expect(isSettingsHash('#/settings')).toBe(true);
    expect(isSettingsHash('#/devices')).toBe(false);
    expect(settingsSectionOf('#/device/passkeys')).toBe('passkeys');
    expect(settingsSectionOf('#/settings/machines')).toBe('machines');
    expect(settingsSectionOf('#/device')).toBeUndefined();
    expect(isMachinesHash('#/machines/laptop')).toBe(true);
  });
});

describe('the Settings page', () => {
  const machines: MachineModel[] = [
    { id: 'laptop', name: 'Laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: Date.now(), build: '0.3.28' },
    { id: 'vps', name: 'VPS', os: 'linux', online: false, agentsRunning: 0, lastSeenMs: Date.now() - 3 * 86_400_000 },
  ];
  // t-5516 step 6: the gallery's sheet draws every section in its groups, each with its anchor; Machines is a place of its own.
  it('draws every section on the gallery sheet, each with its anchor, and leaves Machines out', () => {
    const host: SettingsHost = { reach: { hub: true, agents: false, shared: false }, waiting: 0,
      draw: (section) => <DevicePage device={undefined} only={section as SettingsSection} machines={machines} trustedOn={['laptop']} security={<p>lock</p>} onAddPasskey={async () => ({ ok: true })} /> };
    const html = renderToStaticMarkup(<SettingsSheet path="" host={host} onBack={() => {}} />);
    for (const id of ['appearance', 'notifications', 'passkeys', 'lock', 'terminal', 'keyboard', 'plugins', 'advanced']) expect(html).toContain(`id="settings-${id}"`);
    for (const id of ['appearance', 'notifications', 'terminal', 'keyboard', 'helpers', 'plugins', 'sign-in', 'devices', 'advanced']) expect(html).toContain(`data-settings-section="${id}"`);
    expect(html).not.toContain('id="settings-machines"');
    // The machines' list is not drawn again: only About and updates names each machine, a link to it in Machines (t-5516 step 8).
    expect(html.match(/href="#\/machines\/laptop"/g)).toHaveLength(1);
    expect(html).toContain('data-about-machine="laptop"');
  });
});
