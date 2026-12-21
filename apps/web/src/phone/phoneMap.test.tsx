// @vitest-environment jsdom
// t-12473: the phone's Map switches between the 3D Office and the flat map. Both halves were named "Map", so nothing told them apart,
// and the window's address of the flat map (`#/machines/map`) opened the list of machines.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { OfficeState } from '../office/Office';
import { PhoneOffice } from './Phone';
import { PHONE_FLAT_MAP, PHONE_OFFICE, followHash, phoneScreen, type Trail } from './nav';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
vi.mock('../office/Office', () => ({ default: () => <div data-test-office="" />, Office: () => <div data-test-office="" /> }));
vi.mock('../components/FleetMap', () => ({ FleetMap: () => <div data-test-flat="" /> }));

let host: HTMLElement;
let root: Root;
beforeEach(() => { localStorage.clear(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setLanguage('en'); });
const state = { fleet: [], machines: [], approvals: [], boards: [], messages: [], link: 'live', locations: new Map() } as unknown as OfficeState;
const halves = () => [...host.querySelectorAll('.phone-office [role=radio]')].map((b) => [b.textContent, b.getAttribute('aria-checked')]);

describe("the phone's Map", () => {
  it.each([['en', '3D', 'Map'], ['tr', '3B', 'Harita']])('names its two halves apart (%s)', (lang, office, flat) => {
    setLanguage(lang);
    act(() => root.render(<PhoneOffice state={state} onBack={() => {}} />));
    expect(halves()).toEqual([[office, 'true'], [flat, 'false']]);
  });

  it('opens on the flat map when asked, and keeps no choice of view', () => {
    localStorage.setItem('agora.map.view', 'office');
    act(() => root.render(<PhoneOffice state={state} onBack={() => {}} flat />));
    expect(halves().map(([, on]) => on)).toEqual(['false', 'true']);
    expect(host.querySelector('[data-test-flat]')).not.toBeNull();
    expect(localStorage.getItem('agora.map.view')).toBe('office');
  });
});

describe("the flat map's address on a phone", () => {
  it('is the Map screen on its flat map; #/office stays the 3D one', () => {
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
