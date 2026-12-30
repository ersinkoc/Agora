// @vitest-environment jsdom
// t-3703, ADR-0024 Amendment A: under the window shell a request's one home is the shell (Home's card, the Needs you place and its count).
// The whole window (demo data, no hub) with the shell on: pages that do not draw the shell keep the card or banner, and a notification's
// click lands on the Needs you place with the request chosen there.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from '../App';
import { demoApprovals } from '../fixtures';
import { setLanguage } from '../i18n';
import { attentionPrefs } from '../net/attention';
import { homeNeedsItem } from '../net/homeQueue';
import { runCommand } from '../keys/registry';

// An agent's page loads its terminal later, and jsdom cannot draw one: on a slow machine it came in time to fail the test.
vi.mock('../terminal/TerminalView', () => ({ TerminalView: () => null }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
let focused = true;
const sent: { onclick?: () => void }[] = [];
class FakeNotification {
  static permission: NotificationPermission = 'granted';
  onclick?: () => void;
  constructor() { sent.push(this); }
  close() { /* nothing to close */ }
}

beforeEach(() => {
  setLanguage('en');
  vi.useFakeTimers();
  vi.setSystemTime(1_000_000);
  localStorage.clear();
  attentionPrefs.reset();
  focused = true;
  sent.length = 0;
  vi.spyOn(document, 'hasFocus').mockImplementation(() => focused);
  (globalThis as { Notification?: unknown }).Notification = FakeNotification;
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
  delete (globalThis as { Notification?: unknown }).Notification;
  window.location.hash = '';
  localStorage.clear();
});

const wait = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const card = () => document.querySelector('.attention-card:not([data-review-dialog])');
const banner = () => document.querySelector('.attention-banner');
const place = () => document.querySelector('main[data-place]')?.getAttribute('data-place');

describe('the window shell and a request (t-3703)', () => {
  it('draws no card over the shell, but a page without the shell (an agent\'s own) keeps one', async () => {
    window.location.hash = '#/';
    await act(async () => { root.render(<App />); });
    await wait(3000);
    expect(place()).toBe('home');
    expect(card()).toBeNull();
    expect(banner()).toBeNull();
    // S3: `#/machines` is the Machines place now; an agent's own page (`#/agent/<id>`) is drawn without the shell.
    await act(async () => { window.location.hash = '#/agent/a1'; window.dispatchEvent(new HashChangeEvent('hashchange')); });
    await wait(3000);
    expect(place()).toBeUndefined();
    expect(card() ?? banner()).not.toBeNull();
  });

  it('the palette\'s Settings opens the Settings place, from a page without the shell too', async () => {
    window.location.hash = '#/agent/a1';
    await act(async () => { root.render(<App />); });
    await wait(0);
    expect(place()).toBeUndefined();
    await act(async () => { expect(runCommand('go.settings')).toBe(true); });
    await wait(0);
    expect(window.location.hash).toBe('#/settings');
    expect(place()).toBe('settings');
  });

  it('an old Settings address opens the place on its section, and uses its current address', async () => {
    window.location.hash = '#/device/keyboard';
    await act(async () => { root.render(<App />); });
    await wait(0);
    expect(window.location.hash).toBe('#/settings/keyboard');
    expect(place()).toBe('settings');
    expect(document.querySelector('[data-settings-section]')?.getAttribute('data-settings-section')).toBe('keyboard');
    // An old anchor (sessions, now in Sign-in and lock, which needs a hub) still opens the place; `machines` is a place of its own.
    await act(async () => { window.location.hash = '#/device/sessions'; window.dispatchEvent(new HashChangeEvent('hashchange')); });
    await wait(0);
    expect(window.location.hash).toBe('#/settings/sign-in');
    expect(place()).toBe('settings');
    await act(async () => { window.location.hash = '#/settings/machines'; window.dispatchEvent(new HashChangeEvent('hashchange')); });
    await wait(0);
    expect(window.location.hash).toBe('#/machines');
    expect(place()).toBe('machines');
  });

  it('a notification\'s click opens Home with the request chosen (t-11053)', async () => {
    attentionPrefs.setNotify('generic');
    localStorage.setItem('agora.shell.place', 'board');
    window.location.hash = '#/';
    focused = false;
    await act(async () => { root.render(<App />); });
    await wait(3000);
    expect(place()).toBe('board');
    expect(sent.length).toBeGreaterThan(0);
    focused = true;
    await act(async () => { sent[sent.length - 1]?.onclick?.(); });
    await wait(0);
    expect(place()).toBe('home');
    expect(localStorage.getItem('agora.shell.item')).toBe(homeNeedsItem(demoApprovals[0]?.id ?? ''));
    expect(card()).toBeNull();
  });
});
