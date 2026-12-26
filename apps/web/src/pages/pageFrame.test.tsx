// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { PhonePlaces } from '../phone/PhoneFrame';
import { PageFrame } from './PageFrame';

// A page outside the window (Settings, Machines, this device) on a phone draws the phone's bar (phone.md): Back is a finger-sized icon
// named where it leads, the title is the phone's title, and the window's page links are left to More. A wider window keeps its bar.
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
let narrow = true;
const was = window.matchMedia;
beforeEach(() => {
  setLanguage('en');
  window.matchMedia = ((q: string) => ({ matches: narrow && q.includes('max-width: 699px'), media: q, addEventListener: () => {}, removeEventListener: () => {} })) as unknown as typeof window.matchMedia;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  window.matchMedia = was;
  narrow = true;
});

describe('a page frame', () => {
  it("on a phone is the phone's bar: an icon Back named where it leads, the phone's title, no page links", () => {
    const onBack = vi.fn();
    act(() => root.render(<PageFrame title="Settings" onBack={onBack} backLabel="Back to More"><p>body</p></PageFrame>));
    const back = host.querySelector('header button.phone-iconbtn') as HTMLButtonElement;
    expect(back.getAttribute('aria-label')).toBe('Back to More');
    expect(back.textContent).toBe('');
    expect(host.querySelector('header h1.phone-title')?.textContent).toBe('Settings');
    expect(host.querySelector('header nav')).toBeNull();
    act(() => back.click());
    expect(onBack).toHaveBeenCalledTimes(1);
  });

  it('keeps a field mounted across place, no bar, place and a width change', () => {
    const show = (current?: 'chat' | 'machines') => act(() => root.render(
      <PhonePlaces current={current} needs={0}>
        <PageFrame title="Messages" onBack={() => undefined}><input /></PageFrame>
      </PhonePlaces>));
    for (const place of ['chat', 'machines'] as const) {
      show(place);
      const field = host.querySelector('input')!;
      field.value = 'draft';
      narrow = place !== 'machines';
      show();
      expect(host.querySelector('input')).toBe(field);
      narrow = true;
      show(place);
      expect(host.querySelector('input')).toBe(field);
      expect(field.value).toBe('draft');
    }
  });

  it('keeps focus on the same link as the page changes under the phone bar', () => {
    act(() => root.render(<PhonePlaces current="home" needs={0}><main>Home</main></PhonePlaces>));
    const machines = host.querySelector<HTMLElement>('[data-phone-tab=machines]')!;
    machines.focus();
    act(() => root.render(<PhonePlaces current="machines" needs={1}><PageFrame title="Machines" onBack={() => undefined}>body</PageFrame></PhonePlaces>));
    expect(document.activeElement).toBe(machines);
    expect(machines.getAttribute('aria-current')).toBe('page');
    expect(host.querySelectorAll('nav.phone__bottom')).toHaveLength(1);
    const home = host.querySelector<HTMLElement>('[data-phone-tab=home]')!;
    home.focus();
    act(() => root.render(<PhonePlaces current="home" needs={0}><main>Home</main></PhonePlaces>));
    expect(document.activeElement).toBe(home);
    expect(home.getAttribute('aria-current')).toBe('page');
  });

  // S7a (t-11055) and t-11613: a page that is a place of the phone's bar (Machines) draws the bar under it and has no Back; More is one
  // tap away in its header, as on every place of the bar. A page that is no place of it (Settings above) has neither.
  it('on a phone, as a place of the bar, has the bar, no Back and More in its header', () => {
    act(() => root.render(<PhonePlaces current="machines" needs={0}><PageFrame title="Machines" onBack={() => undefined}><p>body</p></PageFrame></PhonePlaces>));
    expect(host.querySelector('.page-frame__phonenav nav a')?.getAttribute('href')).toBe('#/');
    expect(host.querySelector('header button[aria-label="Back to Home"]')).toBeNull();
    expect(host.querySelector('header [data-phone-more-link]')?.getAttribute('href')).toBe('#/more');
    act(() => root.render(<PageFrame title="Settings" onBack={() => undefined}><p>body</p></PageFrame>));
    expect(host.querySelector('header [data-phone-more-link]')).toBeNull();
  });

  it('on a wider window keeps its bar: Back in words and the page links', () => {
    narrow = false;
    act(() => root.render(<PageFrame title="Machines" onBack={() => undefined}><p>body</p></PageFrame>));
    expect(host.querySelector('header .phone-iconbtn')).toBeNull();
    expect(host.querySelector('header button')?.textContent).toBe('Back to Home');
    expect(host.querySelector('header h1')?.textContent).toBe('Machines');
    expect(host.querySelector('header nav')).not.toBeNull();
  });
});
