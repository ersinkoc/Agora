// @vitest-environment jsdom
// t-12473: the phone's Map switches between the 3D Office and the flat map. Both halves were named "Map", so nothing told them apart,
// and the window's address of the flat map (`#/machines/map`) opened the list of machines.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { OfficeState } from '../office/Office';
import { OfficeViews, useOfficeView } from '../office/OfficeViews';
import { PhoneOffice } from './Phone';
import { DemoNavigation } from '../demoNavigation';
import { PHONE_FLAT_MAP, PHONE_OFFICE, followHash, phoneScreen, type Trail } from './nav';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const preload = vi.hoisted(() => vi.fn());
vi.mock('../office/rendererPart', () => ({ preloadRenderer: preload, Renderer: () => null }));
vi.mock('../office/Office', () => ({
  default: ({ onShowScene }: { onShowScene: () => void }) => <button data-test-office="" onClick={onShowScene} />,
}));
vi.mock('../components/FleetMap', () => ({ FleetMap: () => <div data-test-flat="" /> }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { preload.mockClear(); localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setLanguage('en'); });
const state = { fleet: [], machines: [], approvals: [], boards: [], messages: [], link: 'live', locations: new Map() } as unknown as OfficeState;
const halves = () => [...host.querySelectorAll('.phone-office [role=radio]')].map((b) => [b.textContent, b.getAttribute('aria-checked')]);

describe("the phone's Map", () => {
  it('keeps the Machines navigation on its flat address, including the direct fleet pages and existing Office choices', () => {
    setLanguage('en');
    const visit = vi.fn();
    act(() => root.render(<DemoNavigation.Provider value={visit}><PhoneOffice state={state} onBack={() => {}} flat /></DemoNavigation.Provider>));
    const tabs = [...host.querySelectorAll<HTMLAnchorElement>('[data-machine-fleet-tab]')];
    expect(tabs.map(tab => tab.dataset.machineFleetTab)).toEqual(['health', 'plans', 'jobs', 'updates', 'map']);
    expect(tabs.map(tab => tab.getAttribute('href'))).toEqual(['#/machines', '#/machines/plans', '#/machines?view=jobs', '#/machines?view=updates', '#/machines/map']);
    expect(tabs.find(tab => tab.getAttribute('aria-current') === 'page')?.dataset.machineFleetTab).toBe('map');
    expect(halves().map(([, on]) => on)).toEqual(['false', 'false', 'true']);
    expect(host.querySelector('[data-test-flat]')).not.toBeNull();
    act(() => tabs[2]!.click());
    expect(visit).toHaveBeenLastCalledWith('#/machines?view=jobs');
    act(() => root.render(<PhoneOffice state={state} onBack={() => {}} />));
    expect(host.querySelector('[data-machine-fleet-tab]')).toBeNull();
  });
  it.each([['en', '3D', 'Map'], ['tr', '3B', 'Harita']])('opens Plan and names the three views (%s)', (lang, office, flat) => {
    setLanguage(lang);
    act(() => root.render(<PhoneOffice state={state} onBack={() => {}} />));
    expect(preload).not.toHaveBeenCalled();
    const title = () => host.querySelector('.phone-title')?.textContent;
    expect(title()).toBe(lang === 'tr' ? 'Ofis' : 'Office');
    expect(halves()).toEqual([[office, 'false'], ['Plan', 'true'], [flat, 'false']]);
    act(() => host.querySelectorAll<HTMLButtonElement>('[role=radio]')[2]!.click());
    expect(title()).toBe(flat);
    act(() => host.querySelectorAll<HTMLButtonElement>('[role=radio]')[0]!.click());
    expect(title()).toBe(lang === 'tr' ? 'Ofis' : 'Office');
  });

  it('prepares only the 3D choice on contact, without switching until the click', () => {
    act(() => root.render(<PhoneOffice state={state} onBack={() => {}} />));
    const [scene, , map] = host.querySelectorAll<HTMLButtonElement>('[role=radio]');
    const touch = (element: HTMLElement) => act(() => { element.dispatchEvent(new Event('pointerdown', { bubbles: true })); });
    touch(map!);
    expect(preload).not.toHaveBeenCalled();
    touch(scene!);
    expect(preload).toHaveBeenCalledTimes(1);
    expect(halves()[1]?.[1]).toBe('true');
    act(() => scene!.focus());
    expect(preload).toHaveBeenCalledTimes(2);
  });

  it('shows a route from Plan in 3D without saving a change of view', async () => {
    await act(async () => { root.render(<PhoneOffice key="first" state={state} onBack={() => {}} />); });
    const [scene, plan] = host.querySelectorAll<HTMLButtonElement>('[role=radio]');
    act(() => scene!.click());
    act(() => plan!.click());
    act(() => host.querySelector<HTMLButtonElement>('[data-test-office]')!.click());
    expect(halves()[0]).toEqual(['3D', 'true']);
    act(() => root.render(<PhoneOffice key="next" state={state} onBack={() => {}} />));
    expect(halves()[1]).toEqual(['Plan', 'true']);
  });

  it('remembers a phone selection separately and honours the flat address for just one visit', () => {
    const draw = (key: number, flat = false) => act(() => root.render(<PhoneOffice key={key} state={state} onBack={() => {}} flat={flat} />));
    draw(1);
    act(() => host.querySelector<HTMLButtonElement>('[role=radio]')!.click());
    expect(halves()[0]).toEqual(['3D', 'true']);
    expect(preload).toHaveBeenCalledTimes(1);
    draw(2, true);
    expect(preload).toHaveBeenCalledTimes(1);
    expect(halves()[2]).toEqual(['Map', 'true']);
    draw(3);
    expect(preload).toHaveBeenCalledTimes(2);
    expect(halves()[0]).toEqual(['3D', 'true']);
    expect(localStorage.getItem('agora.office.view.desktop')).toBeNull();
  });

  it('opens on the flat map when asked, and keeps no choice of view', () => {
    localStorage.setItem('agora.map.view', 'office');
    act(() => root.render(<PhoneOffice state={state} onBack={() => {}} flat />));
    expect(halves().map(([, on]) => on)).toEqual(['false', 'false', 'true']);
    expect(host.querySelector('[data-test-flat]')).not.toBeNull();
    expect(localStorage.getItem('agora.map.view')).toBe('office');
  });
});

describe("the flat map's address on a phone", () => {
  it('is the explicit flat address and the regular Office address', () => {
    expect(phoneScreen(PHONE_FLAT_MAP)).toEqual({ kind: 'office', flat: true });
    expect(phoneScreen(PHONE_OFFICE)).toEqual({ kind: 'office' });
    expect(phoneScreen('#/machines/laptop')).not.toMatchObject({ kind: 'office' });
  });

  const walk = (...hashes: string[]) => hashes.slice(1).reduce<Trail>(followHash, { at: hashes[0] ?? '' }).mapFrom;
  it('goes back to where the person came from', () => {
    expect(walk('#/more', PHONE_FLAT_MAP)).toBe('#/more');
    expect(walk('#/projects/p', PHONE_FLAT_MAP, PHONE_FLAT_MAP)).toBe('#/projects/p');
    expect(walk('', PHONE_FLAT_MAP)).toBe('#/');
    expect(walk(PHONE_FLAT_MAP)).toBeUndefined(); // the first address of the visit
  });
  it('an agent opened from the map and left with the browser\'s Back is not where the person came from', () => {
    expect(walk('#/machines', PHONE_FLAT_MAP, '#/agent/n%2Fa', PHONE_FLAT_MAP)).toBe('#/machines');
    expect(walk(PHONE_FLAT_MAP, '#/agent/n%2Fa', PHONE_FLAT_MAP)).toBeUndefined();
    expect(walk('#/machines', PHONE_FLAT_MAP, '#/usage', PHONE_FLAT_MAP)).toBe('#/usage');
  });
});

function DesktopChoice() {
  const [view, choose] = useOfficeView('desktop', false);
  return <OfficeViews view={view} onChange={choose} />;
}

it('opens desktop in 3D, changes with the arrow keys and keeps the phone default separate', () => {
  act(() => root.render(<DesktopChoice />));
  const selected = () => host.querySelector('[aria-checked=true]')?.textContent;
  expect(selected()).toBe('3D');
  expect(preload).toHaveBeenCalledTimes(1);
  act(() => { host.querySelector('[role=radio]')!.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true })); });
  expect(selected()).toBe('Plan');
  act(() => root.render(<DesktopChoice key="again" />));
  expect(selected()).toBe('Plan');
  expect(preload).toHaveBeenCalledTimes(1);
  expect(localStorage.getItem('agora.office.view.phone')).toBeNull();
});
