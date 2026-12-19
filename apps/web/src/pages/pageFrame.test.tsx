// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { PageBarContext, PageFrame } from './PageFrame';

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

  // S7a (t-11055) and t-11613: a page that is a place of the phone's bar (Machines) draws the bar under it and has no Back; More is one
  // tap away in its header, as on every place of the bar. A page that is no place of it (Settings above) has neither.
  it('on a phone, as a place of the bar, has the bar, no Back and More in its header', () => {
    act(() => root.render(<PageBarContext.Provider value={<a href="#/">Home</a>}><PageFrame title="Machines" onBack={() => undefined}><p>body</p></PageFrame></PageBarContext.Provider>));
    expect(host.querySelector('nav.page-frame__phonenav a')?.getAttribute('href')).toBe('#/');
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
