// @vitest-environment jsdom
// The Settings page drawing one section for the shell's Settings place (t-3703): only that section's cards, no page frame, side menu or
// group titles; the full page is unchanged.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../../../i18n';
import { DevicePage, type MyDevice } from '../../../pages/DevicePage';
import type { MachineModel } from '../../../net/view';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });

const NOW = Date.UTC(2026, 11, 7, 12, 0);
const machines: MachineModel[] = [{ id: 'laptop', name: 'laptop', os: 'linux', online: true, agentsRunning: 1, lastSeenMs: NOW - 4000 }];
const other: MyDevice = { id: 'web-aaaa1111', name: 'Chrome · Linux', fingerprint: '7188-eda9', lastUsedMs: NOW - 60_000, trustedOn: [], waiting: true, removed: false };
const page = (over: Partial<Parameters<typeof DevicePage>[0]> & Pick<Parameters<typeof DevicePage>[0], 'only'>) => act(() => root.render(
  <DevicePage device={undefined} now={NOW} machines={machines} trustedOn={['laptop']} others={[other]} security={<p>lock</p>} onAddPasskey={async () => ({ ok: true })} {...over} />));
const titles = () => [...host.querySelectorAll('section.set-card h3')].map((h) => h.textContent);

describe('one Settings section', () => {
  it('draws only the chosen section, without the page frame, the side menu or group titles', () => {
    page({ only: 'keyboard' });
    expect(titles()).toEqual(['Keyboard']);
    expect(host.querySelector('nav')).toBeNull();
    expect(host.querySelector('h1, h2')).toBeNull();
    expect(host.querySelector('[data-settings-only="keyboard"]')).not.toBeNull();
  });

  it('puts the regroup’s cards in their new sections', () => {
    page({ only: 'notifications' });
    expect(titles()).toEqual(['Needs you', 'Sounds']);
    page({ only: 'sign-in' });
    expect(titles()).toEqual(['Passkey']);
    expect(host.textContent).toContain('lock');
    page({ only: 'devices' });
    expect(titles()).toEqual(['Your other devices']);
    page({ only: 'helpers' });
    expect(titles()).toEqual(['Helpers']);
  });

  it('explains unavailable device storage only after loading fails, in both languages', () => {
    page({ only: 'devices', others: [] });
    expect(host.querySelector('#settings-device')).toBeNull();
    page({ only: 'devices', device: null, others: [] });
    expect(host.textContent).toContain('another browser');
    expect(host.querySelector('[data-device-name]')).toBeNull();
    act(() => setLanguage('tr'));
    try {
      page({ only: 'devices', device: null, others: [] });
      expect(host.textContent).toContain('başka bir tarayıcı');
      page({ only: 'keyboard', device: null });
      expect(host.textContent).not.toContain('başka bir tarayıcı');
    } finally { act(() => setLanguage('en')); }
  });

  it('leaves Machines out of every section: it is a place of its own', () => {
    for (const only of ['appearance', 'devices', 'agents', 'helpers'] as const) {
      page({ only });
      expect(titles()).not.toContain('Machines');
    }
  });

  it('ignores rapid double-click on Start again (F516920)', () => {
    const onStartAgain = vi.fn(() => new Promise<boolean>(() => {}));
    page({
      only: 'devices',
      device: { id: 'dev-1', name: 'Chrome', kind: 'browser', lastSeenMs: NOW } as never,
      trustedOn: [],
      removed: true,
      onStartAgain,
    });
    const btn = [...host.querySelectorAll('button')].find((b) => b.textContent?.includes('Start again')) as HTMLButtonElement;
    act(() => {
      btn.click();
      btn.click();
    });
    expect(onStartAgain).toHaveBeenCalledTimes(1);
  });
});
