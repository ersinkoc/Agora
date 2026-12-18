// @vitest-environment jsdom
// t-5516 step 8: About and updates names Agora's version in this window, on the hub (the machine that runs it) and on each machine, and
// opens a machine in Machines, where its update is.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setHubRelease, viewOf } from '../net/hubRelease';
import { setLanguage } from '../i18n';
import { manualAddress } from '../net/manualLink';
import type { MachineModel } from '../net/view';
import { AboutSettings } from './AboutSettings';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  setHubRelease(undefined);
  vi.unstubAllGlobals();
});

const machine = (over: Partial<MachineModel>): MachineModel => ({ id: 'm', name: 'm', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, ...over });

describe('About and updates', () => {
  it('names the window, the hub and each machine with its version', () => {
    act(() => root.render(<AboutSettings version="0.3.61" machines={[
      machine({ id: 'w', name: 'white', os: 'windows', build: '0.3.60', online: false }),
      machine({ id: 'b', name: 'blackview', build: '0.3.61', hubLocal: true }),
      machine({ id: 'g', name: 'gmktec', build: '' }),
    ]} />));
    expect(host.querySelector('[data-about="window"]')?.textContent).toBe('This window0.3.61');
    expect(host.querySelector('[data-about="hub"]')?.textContent).toBe('Your Agora0.3.61runs on blackview');
    const rows = [...host.querySelectorAll<HTMLAnchorElement>('[data-about-machine]')];
    expect(rows.map((r) => r.textContent)).toEqual(['blackview0.3.61', 'gmktecVersion not known', 'white0.3.60Offline']);
    expect(rows.map((r) => r.getAttribute('href'))).toEqual(['#/machines/b', '#/machines/g', '#/machines/w']);
  });

  it('opens the manual of the hub version, or of the window when no machine runs the hub', () => {
    act(() => root.render(<AboutSettings version="0.3.61" machines={[machine({ id: 'b', name: 'blackview', build: '0.3.60', hubLocal: true })]} />));
    const link = () => host.querySelector<HTMLAnchorElement>('[data-about-manual-link]');
    expect(link()?.textContent).toBe('Open the manual for this version');
    expect(link()?.getAttribute('href')).toBe(manualAddress('0.3.60'));
    expect(link()?.target).toBe('_blank');
    act(() => root.render(<AboutSettings version="0.3.61" machines={[]} />));
    expect(link()?.getAttribute('href')).toBe(manualAddress('0.3.61'));
  });

  it('leaves out the hub when no machine of this window runs it, and the machines when there are none', () => {
    act(() => root.render(<AboutSettings version="0.3.61" machines={[]} />));
    expect(host.querySelector('[data-about="window"]')).not.toBeNull();
    expect(host.querySelector('[data-about="hub"]')).toBeNull();
    expect(host.querySelector('[data-about-machines]')).toBeNull();
  });
});

describe('desktop package releases', () => {
  const page = 'https://github.com/example/project/releases';
  const askApp = (response: () => Promise<unknown>) => {
    const invoke = vi.fn(response);
    vi.stubGlobal('isTauri', true);
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
    return invoke;
  };
  const row = () => host.querySelector('[data-about="desktop"]');
  const current = [machine({ hubLocal: true, build: '0.3.68' })];

  it('only shows a release link to an owner, and keeps stable desktop apps on stable releases', async () => {
    const invoke = askApp(async () => ({ version: '0.3.67', releasePage: page }));
    setHubRelease({ list: vi.fn(), keep: vi.fn() }, viewOf({
      hubVersion: '0.3.68', releases: [{ version: '0.3.70' }], available: [{ version: '0.3.72-preview.2' }],
    }));
    await act(async () => root.render(<AboutSettings machines={current} />));
    expect(invoke).toHaveBeenCalledWith('app_release', {});
    expect(row()?.textContent).toBe('Desktop app0.3.67');
    expect(row()?.querySelector('a')).toBeNull();
    await act(async () => root.render(<AboutSettings machines={current} owner />));
    const link = row()?.querySelector('a');
    expect(link?.textContent).toBe('0.3.70 is out');
    expect(link?.href).toBe(`${page}/tag/v0.3.70`);
    expect(link?.target).toBe('_blank');
  });

  it('uses the hub version as another candidate and allows previews for a preview app', async () => {
    askApp(async () => ({ version: '0.3.70-preview.2', releasePage: page }));
    await act(async () => root.render(<AboutSettings machines={[machine({ hubLocal: true, build: '0.3.70-preview.10' })]} owner />));
    expect(row()?.querySelector('a')?.href).toBe(`${page}/tag/v0.3.70-preview.10`);
  });

  it('keeps the existing rows in browsers and older desktop apps', async () => {
    await act(async () => root.render(<AboutSettings machines={current} owner />));
    expect(row()).toBeNull();
    const invoke = askApp(async () => { throw new Error('unknown command'); });
    await act(async () => root.render(<AboutSettings key="old-desktop" machines={current} owner />));
    expect(invoke).toHaveBeenCalledOnce();
    expect(row()).toBeNull();
  });
});
