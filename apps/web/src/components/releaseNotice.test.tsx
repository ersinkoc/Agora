// @vitest-environment jsdom
// ADR-0019 Amendment C (t-5509 slice 3): the owner's window says a newer Agora is available or ready, in Settings › About and updates,
// in Machines and once as a toast; a window without the access (anyone but the owner of the whole hub) says nothing.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { setHubRelease, type HubReleaseAccess, type HubReleaseView } from '../net/hubRelease';
import { appUpdated } from '../net/preloadError';
import type { MachineModel } from '../net/view';
import { canRun, runCommand } from '../keys/registry';
import { AboutSettings } from '../settings/AboutSettings';
import { MachinesReleaseLine, ReleaseToast } from './ReleaseNotice';
import { UpdatedNotice } from './UpdatedNotice';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  localStorage.clear();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  act(() => { setHubRelease(undefined); appUpdated.reset(); });
});

const machine = (over: Partial<MachineModel>): MachineModel => ({ id: 'm', name: 'm', os: 'linux', online: true, agentsRunning: 0, lastSeenMs: 0, ...over });
const machines = [machine({ id: 'b', name: 'blackview', build: '0.3.66', hubLocal: true }), machine({ id: 'g', name: 'gmktec', build: '0.3.66' })];
const view = (over: Partial<HubReleaseView>): HubReleaseView => ({ hubVersion: '0.3.66', phase: 'idle', ...over });
const hub = (keep: () => Promise<void> = async () => undefined): HubReleaseAccess => ({
  list: vi.fn(async () => ({ hubVersion: '0.3.66', releases: [{ version: '0.3.67', channel: 'stable' }] })),
  keep: vi.fn(keep),
});
const text = (sel: string) => host.querySelector(sel)?.textContent?.replace(/[⁨⁩]/g, '');

describe('the release in Settings › About and updates', () => {
  it('says nothing and offers no check without the access', () => {
    act(() => root.render(<AboutSettings version="0.3.66" machines={machines} />));
    expect(host.querySelector('[data-about="release"]')).toBeNull();
    expect(host.querySelector('[data-release-check]')).toBeNull();
  });

  it('offers an available release and keeps it with Get it, then says it is ready and what comes next', async () => {
    const access = hub();
    act(() => setHubRelease(access, view({ available: '0.3.67' })));
    act(() => root.render(<AboutSettings version="0.3.66" machines={machines} />));
    expect(text('[data-about="release"]')).toBe('Agora 0.3.67 is available.Get it');
    await act(async () => { host.querySelector<HTMLButtonElement>('[data-release-get]')?.click(); });
    expect(access.keep).toHaveBeenCalledWith('0.3.67');
    expect(host.querySelector('[data-about="release"]')?.getAttribute('data-release')).toBe('ready');
    expect(text('[data-about="release"]')).toBe(
      'Agora 0.3.67 is ready on your Agora.Update blackview, the machine your Agora runs on, first: run agora update there. Then each machine offers 0.3.67.');
    expect(host.querySelector('[data-release-get]')).toBeNull();
  });

  it('shows the download running and a refusal in words', async () => {
    let refuse: ((e: unknown) => void) | undefined;
    act(() => setHubRelease(hub(() => new Promise<void>((_, r) => { refuse = r; })), view({ available: '0.3.67' })));
    act(() => root.render(<AboutSettings version="0.3.66" machines={machines} />));
    act(() => { host.querySelector<HTMLButtonElement>('[data-release-get]')?.click(); });
    const get = host.querySelector<HTMLButtonElement>('[data-release-get]');
    expect([get?.textContent, get?.disabled]).toEqual(['Downloading…', true]);
    expect(host.querySelector<HTMLButtonElement>('[data-release-check]')?.disabled).toBe(true);
    await act(async () => { refuse?.({ code: 'node.policy_denied', params: { rule: 'release_check_off' } }); });
    expect(host.querySelector('[role="alert"]')?.textContent).toContain('hub-policy.toml turns that off');
  });

  it('says nothing newer is known, and that the check is made at most every 10 minutes, never that one was made', () => {
    act(() => setHubRelease(hub(), view({ none: true })));
    act(() => root.render(<AboutSettings version="0.3.66" machines={machines} />));
    expect(text('[data-release="none"]')).toBe('Nothing newer is known yet. Your Agora looks for new versions at most every 10 minutes, so check again a little later.');
    expect(text('[data-release-check]')).toBe('Check now');
  });
});

describe('the release in Machines and the toast', () => {
  it('says it in the notice area, with Get it while it is only available', () => {
    act(() => setHubRelease(hub(), view({ available: '0.3.67' })));
    act(() => root.render(<MachinesReleaseLine machines={machines} />));
    expect(text('.machines-release')).toBe('Agora 0.3.67 is available.Get it');
    act(() => setHubRelease(hub(), view({ ready: '0.3.67' })));
    expect(host.querySelector('[data-release-get]')).toBeNull();
    expect(text('.machines-release')).toContain('run agora update there');
  });

  // ADR-0019 Amendment C, C3c: when your Agora can restart into an update, one button updates everything instead (getting it first),
  // and the "run agora update there" step is no longer said.
  it('offers Update everything instead of Get it and the agora update step, when your Agora can restart into it', () => {
    const onEverything = vi.fn();
    act(() => setHubRelease(hub(), view({ available: '0.3.67' })));
    act(() => root.render(<MachinesReleaseLine machines={machines} onEverything={onEverything} />));
    expect(host.querySelector('[data-release-get]')).toBeNull();
    act(() => host.querySelector<HTMLButtonElement>('[data-release-everything]')!.click());
    expect(onEverything).toHaveBeenLastCalledWith('0.3.67', false, '0.3.66');
    act(() => setHubRelease(hub(), view({ ready: '0.3.67' })));
    expect(text('.machines-release')).toBe('Agora 0.3.67 is ready on your Agora.Update everything');
    act(() => host.querySelector<HTMLButtonElement>('[data-release-everything]')!.click());
    expect(onEverything).toHaveBeenLastCalledWith('0.3.67', true, '0.3.66');
  });

  it('shows the toast once per version on this device: Later keeps it closed for that version only', () => {
    act(() => setHubRelease(hub(), view({ available: '0.3.67' })));
    act(() => root.render(<ReleaseToast />));
    expect(host.querySelector('[data-release-toast]')?.getAttribute('data-release-toast')).toBe('0.3.67');
    expect(host.querySelector('a')?.getAttribute('href')).toBe('#/device/about');
    act(() => { [...host.querySelectorAll('button')].find((b) => b.textContent === 'Later')?.click(); });
    expect(host.querySelector('[data-release-toast]')).toBeNull();
    // Drawn again (another load of the window): still closed for 0.3.67, open for a newer one.
    act(() => root.render(<><ReleaseToast /></>));
    expect(host.querySelector('[data-release-toast]')).toBeNull();
    act(() => setHubRelease(hub(), view({ available: '0.3.68' })));
    expect(host.querySelector('[data-release-toast]')?.getAttribute('data-release-toast')).toBe('0.3.68');
  });

  // t-18591: it stays until it is answered, so it must not lie over the page's own buttons (the board's Add task).
  it('stands in the status line of the window, with Open and Later, and in the corner only where there is none', () => {
    act(() => setHubRelease(hub(), view({ available: '0.3.67' })));
    const page = (shell: boolean) => <><ReleaseToast />{shell && <div className="shell"><footer data-region="status-line" /></div>}</>;
    act(() => root.render(page(true)));
    const notice = () => host.querySelector('[data-release-toast]');
    expect(notice()?.parentElement?.getAttribute('data-region')).toBe('status-line');
    expect(host.querySelectorAll('[data-release-toast]')).toHaveLength(1);
    expect(notice()?.textContent).toContain('0.3.67');
    expect(notice()?.querySelector('a')?.getAttribute('href')).toBe('#/device/about');
    act(() => root.render(page(false)));
    expect(notice()?.classList.contains('updated-notice')).toBe(true);
    act(() => root.render(page(true)));
    act(() => { [...host.querySelectorAll('button')].find((b) => b.textContent === 'Later')?.click(); });
    expect(notice()).toBeNull();
  });

  // agent-205: a terminal keeps Tab for its program, so without the command the keyboard has no way here (t-6414); Safari tabs only to what
  // carries a tabindex (t-10851).
  it('is reached by "Go to the notice", after "Agora was updated" while that one is there', () => {
    const go = () => { act(() => { runCommand('notice.focus'); }); return document.activeElement?.textContent; };
    act(() => setHubRelease(hub(), view({ available: '0.3.67' })));
    act(() => root.render(<><UpdatedNotice /><ReleaseToast /></>));
    expect(go()).toBe('Open');
    expect([...host.querySelectorAll('[data-release-toast] :is(a, button)')].map((x) => x.getAttribute('tabindex'))).toEqual(['0', '0']);
    act(() => appUpdated.mark());
    expect(go()).toBe('Reload');
    act(() => host.querySelector<HTMLButtonElement>('[data-updated-notice] button[aria-label="Close"]')!.click());
    expect(go()).toBe('Open');
    act(() => { [...host.querySelectorAll('button')].find((b) => b.textContent === 'Later')?.click(); });
    expect(canRun('notice.focus')).toBe(false);
  });
  it('gives the inline one of a page no command', () => {
    act(() => setHubRelease(hub(), view({ available: '0.3.67' })));
    act(() => root.render(<ReleaseToast inline />));
    expect(canRun('notice.focus')).toBe(false);
  });

  it('shows no toast for a release that is only ready', () => {
    act(() => setHubRelease(hub(), view({ ready: '0.3.67' })));
    act(() => root.render(<ReleaseToast />));
    expect(host.querySelector('[data-release-toast]')).toBeNull();
  });
});
