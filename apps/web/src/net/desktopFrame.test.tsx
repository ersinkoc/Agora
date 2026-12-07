// @vitest-environment jsdom
// ADR-0048 Amendment E (t-4082): the page draws the window's frame only once the desktop app answered yes to its claim, gives the
// frame back when it goes, and its three buttons call exactly Tauri's three window commands.
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';
import { claimFrame, looksMaximized, useOwnFrame, windowAction } from './desktopFrame';
import { WindowButtons } from '../shell/WindowButtons';
import { setLanguage } from '../i18n';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const app = (invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown>) => ({ isTauri: true, __TAURI_INTERNALS__: { invoke } });

describe('the window frame (Amendment E)', () => {
  it('is the page\'s only where the app answered true to the claim', async () => {
    expect(await claimFrame(true, undefined)).toBe(false);
    expect(await claimFrame(true, { isTauri: false })).toBe(false);
    expect(await claimFrame(true, app(async () => false))).toBe(false);
    expect(await claimFrame(true, app(async () => undefined))).toBe(false);
    expect(await claimFrame(true, app(async () => { throw new Error('not allowed'); }))).toBe(false);
    expect(await claimFrame(true, app(async () => true))).toBe(true);
    const calls: unknown[] = [];
    expect(await claimFrame(false, app(async (cmd, args) => { calls.push([cmd, args]); return true; }))).toBe(false);
    expect(calls).toEqual([['window_frame', { own: false }]]);
  });

  it('is claimed while the shell is shown, and given back when it goes', async () => {
    const calls: unknown[] = [];
    const w = app(async (cmd, args) => { calls.push([cmd, args]); return true; });
    const seen: boolean[] = [];
    function Probe() { seen.push(useOwnFrame(w)); return null; }
    const host = document.createElement('div');
    const root = createRoot(host);
    await act(async () => { root.render(<Probe />); });
    expect(seen.at(-1)).toBe(true);
    await act(async () => { root.unmount(); });
    expect(calls).toEqual([['window_frame', { own: true }], ['window_frame', { own: false }]]);
  });

  it('asks nothing outside the desktop app', async () => {
    const seen: boolean[] = [];
    function Probe() { seen.push(useOwnFrame({})); return null; }
    const root = createRoot(document.createElement('div'));
    await act(async () => { root.render(<Probe />); });
    expect(seen.every((s) => s === false)).toBe(true);
    await act(async () => { root.unmount(); });
  });

  it('calls only the three window commands', async () => {
    const calls: string[] = [];
    const w = app(async (cmd) => { calls.push(cmd); return undefined; });
    windowAction('minimize', w);
    windowAction('toggle_maximize', w);
    windowAction('close', w);
    expect(calls).toEqual(['plugin:window|minimize', 'plugin:window|toggle_maximize', 'plugin:window|close']);
  });

  it('reads maximized from the window\'s own geometry', () => {
    const screen = { availWidth: 1920, availHeight: 1040 } as Screen;
    expect(looksMaximized({ outerWidth: 1920, outerHeight: 1040, screen })).toBe(true);
    expect(looksMaximized({ outerWidth: 1200, outerHeight: 800, screen })).toBe(false);
  });

  it('draws minimize, maximize or restore, and close, each named', async () => {
    setLanguage('en');
    vi.stubGlobal('isTauri', true);
    const host = document.createElement('div');
    const root = createRoot(host);
    await act(async () => { root.render(<WindowButtons />); });
    const names = [...host.querySelectorAll('button')].map((b) => b.getAttribute('aria-label'));
    expect(names).toEqual(['Minimize', expect.stringMatching(/^(Maximize|Restore)$/), 'Close']);
    await act(async () => { root.unmount(); });
    vi.unstubAllGlobals();
  });
});
