// The desktop app's "open in the browser" bridge (net/desktopBrowser.ts): it names the one command and passes nothing.
import { describe, expect, it, vi } from 'vitest';
import { openHubInBrowser } from './desktopBrowser';

const app = (invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown>) => ({ isTauri: true, __TAURI_INTERNALS__: { invoke } });

describe('opening the hub in the browser', () => {
  it('asks the app for its one command with no address of the page', async () => {
    const invoke = vi.fn(async () => undefined);
    expect(await openHubInBrowser(app(invoke))).toBe(true);
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith('open_hub_in_browser', {});
  });

  it('says no outside the app, and when the app refuses or does not have the command', async () => {
    expect(await openHubInBrowser(undefined)).toBe(false);
    expect(await openHubInBrowser({})).toBe(false);
    expect(await openHubInBrowser({ isTauri: false, __TAURI_INTERNALS__: { invoke: async () => undefined } })).toBe(false);
    expect(await openHubInBrowser(app(async () => { throw 'refused'; }))).toBe(false);
  });

  it('counts a second ask within the app\'s 2 s gap as opened, since the first is already on its way', async () => {
    expect(await openHubInBrowser(app(async () => { throw 'busy'; }))).toBe(true);
    // Any other refusal still says no, including an app older than the command.
    expect(await openHubInBrowser(app(async () => { throw 'Command open_hub_in_browser not found'; }))).toBe(false);
  });
});
