// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { MachinesPage } from '../screens';
import { PHONE_QUERY } from './width';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLElement, root: Root;
beforeEach(() => {
  setLanguage('en'); localStorage.clear();
  vi.stubGlobal('matchMedia', (media: string) => ({ media, matches: media === PHONE_QUERY,
    addEventListener: () => {}, removeEventListener: () => {} }));
  host = document.createElement('div'); document.body.append(host); root = createRoot(host);
});
afterEach(() => { act(() => root.unmount()); host.remove(); vi.unstubAllGlobals(); });

it('keeps every phone list-page tab outside the variable notices and actions above its body', async () => {
  for (const page of ['health', 'plans', 'jobs', 'updates'] as const) {
    await act(async () => {
      root.render(<MachinesPage machines={[{ id: 'one', name: 'One', online: true, os: 'linux', agentsRunning: 0, lastSeenMs: Date.now() }]}
        onBack={() => {}} focus={page === 'plans' ? 'plans' : undefined} fleetPage={page === 'jobs' || page === 'updates' ? page : undefined} />);
      await new Promise(resolve => setTimeout(resolve, 10));
    });
    const tabs = [...host.querySelectorAll('[data-machine-fleet-tab]')];
    expect(tabs).toHaveLength(5);
    expect(tabs.find(tab => tab.getAttribute('aria-current') === 'page')?.getAttribute('data-machine-fleet-tab')).toBe(page);
    for (const tab of tabs) expect(tab.closest('.machines')).toBeNull();
  }
});
