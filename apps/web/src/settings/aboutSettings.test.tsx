// @vitest-environment jsdom
// t-5516 step 8: About and updates names Agora's version in this window, on the hub (the machine that runs it) and on each machine, and
// opens a machine in Machines, where its update is.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage } from '../i18n';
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

  it('leaves out the hub when no machine of this window runs it, and the machines when there are none', () => {
    act(() => root.render(<AboutSettings version="0.3.61" machines={[]} />));
    expect(host.querySelector('[data-about="window"]')).not.toBeNull();
    expect(host.querySelector('[data-about="hub"]')).toBeNull();
    expect(host.querySelector('[data-about-machines]')).toBeNull();
  });
});
