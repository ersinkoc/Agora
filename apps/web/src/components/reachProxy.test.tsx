// @vitest-environment jsdom
// ADR-0067 Amendment B (t-15510): the public-name card on the way-in page, loaded with its own words only where the machine takes it.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { agora } from '../gen/agora';
import type { Reach } from '../net/hubReach';
import { ReachSettings } from './ReachSettings';
import type { ProxyResult, SendProxy } from './ReachProxy';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const base: Reach = { passwordSet: true, listen: { addr: '127.0.0.1:7443', beyondLoopback: false, public: false }, tailscale: { state: 'not_installed', name: '' },
  foreignServe: false, funnel: false, proxy: { state: 'off', hosts: [], header: '' }, names: [], fromWindow: false, proxyFromWindow: true };
let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setLanguage('en'); });
const wait = async (until: () => boolean) => { for (let i = 0; i < 100 && !until(); i++) await act(async () => { await new Promise((r) => setTimeout(r, 20)); }); };
const card = () => host.querySelector('[data-reach-proxy]');
const show = async (reach: Reach, send?: SendProxy) => {
  await act(async () => { root.render(<ReachSettings load={async () => reach} sendProxy={send} />); });
  await wait(() => card() !== null);
};
const type = (input: HTMLInputElement, value: string) => act(() => {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(input, value);
  input.dispatchEvent(new Event('input', { bubbles: true }));
});
const button = () => [...host.querySelectorAll<HTMLButtonElement>('[data-reach-proxy] button:not(.kit-copy__btn)')].at(-1) as HTMLButtonElement;
/** A sender that records what each press signed, with a real key, and answers `answer`. */
function sender(answer: ProxyResult | (() => Promise<ProxyResult>) = {}) {
  const signed: agora.v1.IRemoteProxy[] = [];
  const send = vi.fn<SendProxy>(async (build) => {
    const keys = await crypto.subtle.generateKey({ name: 'ECDSA', namedCurve: 'P-256' }, true, ['sign', 'verify']);
    signed.push(await build({ id: 'browser', keys, publicKeyHex: '' }, 'laptop'));
    return typeof answer === 'function' ? answer() : answer;
  });
  return { send, signed };
}

describe('the public-name card', () => {
  it('only says the commands, with no control, unless the machine takes it from this window, whatever A3 says', async () => {
    const { send } = sender();
    await act(async () => { root.render(<ReachSettings load={async () => ({ ...base, proxyFromWindow: false, fromWindow: true })} sendProxy={send} />); });
    await wait(() => host.querySelector('[data-reach]') !== null);
    await wait(() => card() !== null);
    expect(card()?.getAttribute('data-reach-proxy')).toBe('none');
    expect(host.textContent).toContain('agora remote proxy --trust-header');
    // One child: `.set-item__meta` sets a dot between its children, which stood beside each command.
    expect(card()?.querySelector('.set-item__meta')?.childElementCount).toBe(1);
    expect(host.querySelector('[data-reach-proxy] button, [data-reach-proxy] input')).toBeNull();
    expect(send).not.toHaveBeenCalled();
    // Nor without a signing device.
    act(() => root.unmount()); root = createRoot(host);
    await act(async () => { root.render(<ReachSettings load={async () => base} />); });
    await wait(() => card() !== null);
    expect(card()?.getAttribute('data-reach-proxy')).toBe('none');
  });
  it('signs exactly the name and header shown, in their signed form, only after the warning is acknowledged, anew at each press', async () => {
    const { send, signed } = sender();
    await show(base, send);
    expect(card()?.getAttribute('data-reach-proxy')).toBe('off');
    expect(host.textContent).toContain('sign-in page');
    const [name, header] = [...host.querySelectorAll<HTMLInputElement>('[data-reach-proxy] input:not([type=checkbox])')] as [HTMLInputElement, HTMLInputElement];
    expect(button().disabled).toBe(true);
    await type(name, 'https://hub.example.com');
    expect(host.querySelector('[data-reach-proxy] [role="alert"]')?.textContent).toContain('is not a public name');
    await type(name, 'Hub.Example.com.');
    await type(header, 'CF-Connecting-IP');
    expect(host.querySelector('[data-reach-proxy] [role="alert"]')).toBeNull();
    expect(button().disabled).toBe(true);
    act(() => { host.querySelector<HTMLInputElement>('[data-reach-proxy] input[type=checkbox]')?.click(); });
    expect(button().disabled).toBe(false);
    await act(async () => { button().click(); });
    await wait(() => signed.length === 1 && host.querySelector('[data-reach-proxy] .set-item__meta[role="status"]') !== null);
    expect(send).toHaveBeenCalledTimes(1);
    expect(signed[0]).toMatchObject({ header: 'cf-connecting-ip', host: 'hub.example.com', signerDeviceId: 'browser' });
    expect(host.textContent).toContain('now answers to hub.example.com');
  });
  it('reads a name already set as set, not as an error', async () => {
    const { send } = sender({ refusal: 'remote.proxy_present' });
    await show(base, send);
    const [name, header] = [...host.querySelectorAll<HTMLInputElement>('[data-reach-proxy] input:not([type=checkbox])')] as [HTMLInputElement, HTMLInputElement];
    await type(name, 'hub.example.com'); await type(header, 'cf-connecting-ip');
    act(() => { host.querySelector<HTMLInputElement>('[data-reach-proxy] input[type=checkbox]')?.click(); });
    await act(async () => { button().click(); });
    await wait(() => host.querySelector('[data-reach-proxy] .set-item__meta[role="status"]') !== null);
    expect(host.querySelector('[data-reach-proxy] .set-item__meta[role="status"]')?.textContent).toContain('already set up');
    expect(host.querySelector('[data-reach-proxy] [role="alert"]')).toBeNull();
  });
  it('says a refusal in words and signs again at the next press', async () => {
    const { send, signed } = sender({ refusal: 'remote.proxy_changed' });
    await show({ ...base, proxy: { state: 'on', hosts: ['hub.example.com'], header: 'cf-connecting-ip' } }, send);
    expect(card()?.getAttribute('data-reach-proxy')).toBe('on');
    await act(async () => { button().click(); });
    await wait(() => host.querySelector('[data-reach-proxy] [role="alert"]') !== null);
    expect(host.querySelector('[data-reach-proxy] [role="alert"]')?.textContent).toContain('do not match this request');
    await act(async () => { button().click(); });
    await wait(() => signed.length === 2);
    expect(signed.map((s) => s.host)).toEqual(['hub.example.com', 'hub.example.com']);
    expect(signed[0]?.header).toBe('cf-connecting-ip');
    expect(signed[0]?.nonce).not.toEqual(signed[1]?.nonce);
  });
  it('leaves a record with more than one name, or a damaged one, to the command line, with no control', async () => {
    for (const proxy of [{ state: 'on' as const, hosts: ['a.example.com', 'b.example.com'], header: 'cf-connecting-ip' }, { state: 'on' as const, hosts: ['a.example.com'], header: '' },
      { state: 'damaged' as const, hosts: [], header: '' }]) {
      act(() => root.unmount()); root = createRoot(host);
      await show({ ...base, proxy }, sender().send);
      expect(card()?.getAttribute('data-reach-proxy')).toBe('cli');
      expect(host.querySelector('[data-reach-proxy] button')).toBeNull();
    }
  });
  it('gives the lines for cloudflared, folded, for the name typed or set, and none where it would not reach the hub', async () => {
    const { send } = sender();
    const lines = () => host.querySelector('[data-reach-tunnel] code.kit-copy__text')?.textContent;
    await show(base, send);
    expect(lines()).toBeUndefined();
    const name = host.querySelector<HTMLInputElement>('[data-reach-proxy] input:not([type=checkbox])') as HTMLInputElement;
    await type(name, 'Hub.Example.com.');
    expect(lines()).toContain('- hostname: hub.example.com\n    service: https://127.0.0.1:7443\n');
    expect(host.querySelector<HTMLDetailsElement>('[data-reach-tunnel]')?.open).toBe(false);
    await type(name, 'not a name');
    expect(lines()).toBeUndefined();
    const proxy = { state: 'on' as const, hosts: ['a.example.com'], header: 'cf-connecting-ip' };
    act(() => root.unmount()); root = createRoot(host);
    await show({ ...base, proxy }, send);
    expect(lines()).toContain('- hostname: a.example.com\n');
    act(() => root.unmount()); root = createRoot(host);
    await show({ ...base, proxy, listen: { addr: '192.0.2.7:7443', beyondLoopback: true, public: false } }, send);
    expect(lines()).toBeUndefined();
  });
  it('speaks Turkish with its own words', async () => {
    setLanguage('tr');
    await show(base, sender().send);
    expect(host.textContent).toContain('Genel ad');
    expect(host.textContent).toContain('Anlıyorum');
  });
});
