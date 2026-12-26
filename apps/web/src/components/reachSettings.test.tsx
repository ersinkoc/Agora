// @vitest-environment jsdom
// ADR-0067 Amendment A, A2: the owner's read-only "Reach from anywhere" card.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import { CommandError } from '../net/live';
import type { Reach } from '../net/hubReach';
import { ReachSettings, type AccessResult } from './ReachSettings';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const base: Reach = { passwordSet: true, listen: { addr: '0.0.0.0:7443', beyondLoopback: true, public: false }, tailscale: { state: 'ok', name: 'box.tail1234.ts.net' },
  serve: { name: 'box.tail1234.ts.net', port: 8443 }, foreignServe: false, funnel: false, proxy: { state: 'off', hosts: [], header: '' }, names: [], fromWindow: false, proxyFromWindow: false };
let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); });
const reachLoaded = () => host.querySelector('[data-reach]') !== null;
const show = async (load: () => Promise<Reach | undefined>, address?: string) => {
  await act(async () => { root.render(<ReachSettings load={load} address={address} />); });
  // the code's chunk loads on demand: wait for it, a loaded machine included
  for (let i = 0; i < 100 && address && reachLoaded() && !host.querySelector('svg[data-qr]'); i++) await act(async () => { await new Promise((r) => setTimeout(r, 20)); });
};

describe('the reach card', () => {
  it('says each way in as words, and what it cannot check', async () => {
    await show(async () => base);
    const text = host.textContent ?? '';
    expect(text).toContain('Reach from anywhere');
    expect(host.querySelector('.set-card__block')?.textContent).toContain('HTTPS certificates');
    expect(text).toContain('Set');
    expect(text).toContain('0.0.0.0:7443 · reachable beyond this machine');
    expect(text).toContain('Signed in as box.tail1234.ts.net');
    expect(text).toContain('box.tail1234.ts.net:8443');
    expect(text).toContain('checked when you turn the address on');
    expect(host.querySelector('.text-danger')).toBeNull();
  });
  it('warns, in the danger role, of Funnel and of a rule Agora did not set up, and of a damaged proxy file', async () => {
    await show(async () => ({ ...base, funnel: true, foreignServe: true, proxy: { state: 'damaged', hosts: [], header: '' } }));
    expect(host.querySelectorAll('.text-danger')).toHaveLength(2);
    expect(host.textContent).toContain('Tailscale Funnel is on');
    expect(host.textContent).toContain('settings file is damaged');
  });
  it('lists public names and shows the words for a machine with no Tailscale and no password', async () => {
    await show(async () => ({ ...base, passwordSet: false, listen: undefined, serve: undefined, tailscale: { state: 'not_installed', name: '' },
      proxy: { state: 'on', hosts: ['agora.example.com'], header: '' } }));
    const text = host.textContent ?? '';
    expect(text).toContain('Not set. Set one');
    expect(text).toContain('Not running here');
    expect(text).toContain('Not installed');
    expect(text).toContain('agora.example.com');
  });
  it('says it could not read, never a half card', async () => {
    await show(async () => undefined);
    expect(host.querySelector('.set-card__block [role="alert"]')?.textContent).toContain('could not be read');
    expect(host.querySelector('[data-reach]')).toBeNull();
  });
  it('draws a QR code of the address given, and only the address, once the card has its answer', async () => {
    await show(async () => base, 'https://box.tail1234.ts.net');
    const svg = host.querySelector('svg[data-qr]');
    expect(svg?.getAttribute('aria-label')).toBe('QR code of https://box.tail1234.ts.net');
    expect(svg?.querySelector('path')?.getAttribute('d')?.startsWith('M4 4h7')).toBe(true);
    expect(host.querySelector('[data-reach-open]')?.textContent).toContain('Open it from another device');
  });
  it('draws no code without an address (this machine\'s own names) and none while the answer failed', async () => {
    await show(async () => base);
    expect(host.querySelector('svg[data-qr]')).toBeNull();
    await show(async () => undefined, 'https://box.tail1234.ts.net');
    expect(host.querySelector('svg[data-qr]')).toBeNull();
  });
  describe('turning Tailscale access on or off (ADR-0067 Amendment A3)', () => {
    const press = async (name: RegExp) => {
      const b = [...host.querySelectorAll('button')].find((x) => name.test(x.textContent ?? ''));
      await act(async () => { b?.click(); });
      return b;
    };
    it('shows no button unless the machine takes it and this device can sign', async () => {
      await show(async () => base);
      expect(host.querySelector('[data-reach-access]')).toBeNull();
      await act(async () => { root.render(<ReachSettings load={async () => ({ ...base, fromWindow: true })} />); });
      expect(host.querySelector('[data-reach-access]')).toBeNull();
      expect(host.querySelector('.set-card__desc')?.textContent).toContain('agora remote');
    });
    it('offers "turn off" while an address is set up, sends the decision, and says it is off', async () => {
      const calls: boolean[] = [];
      const toggle = async (on: boolean) => { calls.push(on); return {}; };
      await act(async () => { root.render(<ReachSettings load={async () => ({ ...base, fromWindow: true })} toggle={toggle} />); });
      expect(host.querySelector('[data-reach-access]')?.textContent).toContain('Turn off Tailscale access');
      const description = host.querySelector('.set-card__desc')?.textContent;
      expect(description).toContain('Tailscale');
      expect(description).not.toContain('Read only');
      await press(/Turn off/);
      expect(calls).toEqual([false]);
      expect(host.querySelector('[role="status"]')?.textContent).toBe('Tailscale access is off.');
      expect(host.querySelector('[data-reach-access]')?.textContent).toContain('Turn on Tailscale access');
    });
    it('offers "turn on" with no address, and says the address it is on at', async () => {
      const toggle = async () => ({ address: 'https://box.tail1234.ts.net:8443' });
      await act(async () => { root.render(<ReachSettings load={async () => ({ ...base, serve: undefined, fromWindow: true })} toggle={toggle} />); });
      await press(/Turn on/);
      expect(host.querySelector('[role="status"]')?.textContent).toContain('on at https://box.tail1234.ts.net:8443');
    });
    it('says a machine\'s refusal and a refused command in words, and changes nothing shown', async () => {
      let next: () => Promise<{ refusal?: string; refusalParam?: string }> = async () => ({ refusal: 'remote.password_required' });
      const toggle = () => next();
      await act(async () => { root.render(<ReachSettings load={async () => ({ ...base, serve: undefined, fromWindow: true })} toggle={toggle} />); });
      await press(/Turn on/);
      expect(host.querySelector('[role="alert"]')?.textContent).toContain('Set a screen password first');
      next = async () => ({ refusal: 'remote.serve_port_in_use', refusalParam: '443' });
      await press(/Turn on/);
      expect(host.querySelector('[role="alert"]')?.textContent).toContain('Port 443');
      next = async () => { throw Object.assign(new Error('x'), { code: 'node.policy_denied', params: { rule: 'remote_from_window_off' } }); };
      await press(/Turn on/);
      expect(host.querySelector('[role="alert"]')?.textContent).toContain('remote.from_window');
      expect(host.querySelector('[data-reach-access]')?.textContent).toContain('Turn on Tailscale access');
    });
    // t-13635 row 9: a change whose answer was lost may have happened. The card says so, never that the machine is not connected, and
    // is read again once the connection is back (at once when it stayed).
    // The hub gives the same reach answer again for 10 s (REACH_TTL): a read before then shows the state from before the change.
    const hubWithTtl = (before: Reach, after: Reach) => {
      let changedAt: number | undefined;
      const load = vi.fn(async () => (changedAt !== undefined && Date.now() >= changedAt + 10_000 ? after : before));
      return { load, change: () => { changedAt = Date.now(); } };
    };
    it('says a turn on whose answer was lost may have happened, offers nothing until a fresh read, and reads again when the connection is back', async () => {
      vi.useFakeTimers();
      try {
        const hub = hubWithTtl({ ...base, serve: undefined, fromWindow: true }, { ...base, fromWindow: true });
        let fail: (e: unknown) => void = () => {};
        const toggle = () => { hub.change(); return new Promise<AccessResult>((_, reject) => { fail = reject; }); };
        await act(async () => { root.render(<ReachSettings load={hub.load} toggle={toggle} linkLive />); });
        await press(/Turn on/);
        await act(async () => { root.render(<ReachSettings load={hub.load} toggle={toggle} linkLive={false} />); });
        await act(async () => { fail(new CommandError('node.offline', {}, true)); });
        const said = host.querySelector('[role="status"], [role="alert"]')?.textContent;
        expect(said).not.toBe(t('reach-access-err-offline'));
        expect(said).toBe(t('reach-access-lost'));
        expect(t('reach-access-lost')).not.toBe('reach-access-lost');
        // Back at once: the hub still gives the old answer, so no button yet (it would say "Turn on" while access is on).
        await act(async () => { root.render(<ReachSettings load={hub.load} toggle={toggle} linkLive />); });
        expect(host.querySelector('[data-reach-access] button')).toBeNull();
        await act(async () => { await vi.advanceTimersByTimeAsync(11_000); });
        expect(host.querySelector('[data-reach-access] button')?.textContent).toContain('Turn off');
      } finally { vi.useRealTimers(); }
    });
    it('after a lost answer while the connection stayed, says it reads again in a few seconds and offers the new state only then', async () => {
      vi.useFakeTimers();
      try {
        const hub = hubWithTtl({ ...base, fromWindow: true }, { ...base, serve: undefined, fromWindow: true });
        const toggle = async () => { hub.change(); throw new CommandError('node.timeout'); };
        await act(async () => { root.render(<ReachSettings load={hub.load} toggle={toggle} linkLive />); });
        await press(/Turn off/);
        expect(host.querySelector('[role="status"], [role="alert"]')?.textContent).toBe(t('reach-access-lost-soon'));
        expect(t('reach-access-lost-soon')).not.toBe('reach-access-lost-soon');
        expect(host.querySelector('[data-reach-access] button')).toBeNull();
        // A read in between gives the old state, and brings no button back.
        await act(async () => { await vi.advanceTimersByTimeAsync(5_000); });
        expect(host.querySelector('[data-reach-access] button')).toBeNull();
        await act(async () => { await vi.advanceTimersByTimeAsync(6_000); });
        expect(host.querySelector('[data-reach-access] button')?.textContent).toContain('Turn on');
      } finally { vi.useRealTimers(); }
    });
    it('while this window is not connected, offers no button and says the card is from before', async () => {
      await act(async () => { root.render(<ReachSettings load={async () => ({ ...base, fromWindow: true })} toggle={async () => ({})} linkLive={false} />); });
      expect(host.querySelector('[data-reach-access] button')).toBeNull();
      expect(host.querySelector('[data-reach-away]')?.textContent).toBe(t('reach-access-away'));
      expect(t('reach-access-away')).not.toBe('reach-access-away');
    });
    it('says a change never sent because the connection went at the press changed nothing, and blames no machine', async () => {
      let fail: (e: unknown) => void = () => {};
      const toggle = () => new Promise<AccessResult>((_, reject) => { fail = reject; });
      const load = async () => ({ ...base, fromWindow: true });
      await act(async () => { root.render(<ReachSettings load={load} toggle={toggle} linkLive />); });
      await press(/Turn off/);
      await act(async () => { root.render(<ReachSettings load={load} toggle={toggle} linkLive={false} />); });
      await act(async () => { fail(new CommandError('node.offline')); });
      expect(host.querySelector('[role="alert"]')?.textContent).toBe(t('reach-access-err-away'));
      expect(t('reach-access-err-away')).not.toBe('reach-access-err-away');
    });
    it('ignores rapid double-click on access toggle before re-render (F516926)', async () => {
      const toggle = vi.fn(() => new Promise<never>(() => {}));
      await act(async () => { root.render(<ReachSettings load={async () => ({ ...base, serve: undefined, fromWindow: true })} toggle={toggle} />); });
      const btn = host.querySelector('[data-reach-access] button') as HTMLButtonElement;
      act(() => {
        btn.click();
        btn.click();
      });
      expect(toggle).toHaveBeenCalledTimes(1);
    });

    it('resets busy and ignores stale toggle resolution when toggle drops to undefined and recovers', async () => {
      let resolveStale!: (v: { address: string }) => void;
      const staleToggle = vi.fn(() => new Promise<{ address: string }>((r) => { resolveStale = r; }));
      const load = async () => ({ ...base, serve: undefined, fromWindow: true });
      await act(async () => { root.render(<ReachSettings load={load} toggle={staleToggle} />); });
      const btn1 = host.querySelector('[data-reach-access] button') as HTMLButtonElement;
      await act(async () => { btn1.click(); });
      expect(staleToggle).toHaveBeenCalledTimes(1);
      expect(btn1.disabled).toBe(true);

      await act(async () => { root.render(<ReachSettings load={load} toggle={undefined} />); });
      const freshToggle = vi.fn(async () => ({ address: 'https://fresh.ts.net' }));
      await act(async () => { root.render(<ReachSettings load={load} toggle={freshToggle} />); });
      const btn2 = host.querySelector('[data-reach-access] button') as HTMLButtonElement;
      expect(btn2.disabled).toBe(false);

      resolveStale({ address: 'https://stale.ts.net' });
      await act(async () => { await Promise.resolve(); });
      expect(host.textContent).not.toContain('stale.ts.net');

      await act(async () => { btn2.click(); });
      expect(freshToggle).toHaveBeenCalledTimes(1);
      expect(host.textContent).toContain('fresh.ts.net');
    });
  });
});
