import { describe, expect, it, vi } from 'vitest';
import { loadReach } from './hubReach';

const good = {
  passwordSet: true, listen: { addr: '0.0.0.0:7443', beyondLoopback: true, lan: true, tailnet: false, public: false },
  tailscale: { state: 'ok', name: 'box.tail1234.ts.net' }, serve: { name: 'box.tail1234.ts.net', port: 8443 }, foreignServe: false,
  funnel: false, proxy: { state: 'off', hosts: [], header: '' }, names: ['box.tail1234.ts.net'], publicUrlHost: '',
};
const answer = (body: unknown, status = 200) => vi.fn(async () => new Response(JSON.stringify(body), { status }));

// ADR-0067 Amendment A, A2: the window takes only the shape it expects; anything else is "could not be read", never half a place.
describe('loadReach', () => {
  it('reads the owner\'s answer with the session token and keeps only what the place shows', async () => {
    const f = answer(good);
    const r = await loadReach('tok', f as unknown as typeof fetch);
    expect(f).toHaveBeenCalledWith('/api/reach', { headers: { accept: 'application/json', authorization: 'Bearer tok' } });
    expect(r).toEqual({
      passwordSet: true, listen: { addr: '0.0.0.0:7443', beyondLoopback: true, public: false }, tailscale: { state: 'ok', name: 'box.tail1234.ts.net' },
      serve: { name: 'box.tail1234.ts.net', port: 8443 }, foreignServe: false, funnel: false, proxy: { state: 'off', hosts: [], header: '' }, names: ['box.tail1234.ts.net'], fromWindow: false, proxyFromWindow: false,
    });
  });
  it('takes fromWindow only when it is exactly true', async () => {
    expect((await loadReach('t', answer({ ...good, fromWindow: true }) as unknown as typeof fetch))?.fromWindow).toBe(true);
    for (const v of ['true', 1, null]) expect((await loadReach('t', answer({ ...good, fromWindow: v }) as unknown as typeof fetch))?.fromWindow).toBe(false);
  });
  it('takes proxyFromWindow only when it is exactly true, never from fromWindow, and the record\'s header', async () => {
    const read = async (b: object) => loadReach('t', answer({ ...good, ...b }) as unknown as typeof fetch);
    expect((await read({ proxyFromWindow: true }))?.proxyFromWindow).toBe(true);
    expect((await read({ fromWindow: true }))?.proxyFromWindow).toBe(false);
    for (const v of ['true', 1, null]) expect((await read({ proxyFromWindow: v }))?.proxyFromWindow).toBe(false);
    expect((await read({ proxy: { state: 'on', hosts: ['hub.example.com'], header: 'cf-connecting-ip' } }))?.proxy.header).toBe('cf-connecting-ip');
    expect((await read({ proxy: { state: 'on', hosts: ['hub.example.com'] } }))?.proxy.header).toBe('');
  });
  it('accepts a hub with no listener and no rule', async () => {
    const r = await loadReach('t', answer({ ...good, listen: null, serve: null }) as unknown as typeof fetch);
    expect(r?.listen).toBeUndefined();
    expect(r?.serve).toBeUndefined();
  });
  it('says nothing for a refusal, a failed read or an answer of another shape', async () => {
    expect(await loadReach('t', answer({}, 403) as unknown as typeof fetch)).toBeUndefined();
    expect(await loadReach('t', (async () => { throw new Error('down'); }) as unknown as typeof fetch)).toBeUndefined();
    for (const bad of [{ ...good, passwordSet: 'yes' }, { ...good, tailscale: { state: 'wide-open', name: '' } }, { ...good, proxy: { state: 'on', hosts: [1] } },
      { ...good, names: 'x' }, { ...good, serve: { name: 'a', port: '8443' } }, { ...good, tailscale: undefined }]) {
      expect(await loadReach('t', answer(bad) as unknown as typeof fetch), JSON.stringify(bad)).toBeUndefined();
    }
  });
});

import { openAddress } from './hubReach';

// ADR-0067 Amendment A, A5.4: the QR is of the page's own address, and only where another device could use it.
describe('openAddress', () => {
  const at = (protocol: string, host: string, hostname = host.replace(/:\d+$/, '')) => openAddress({ protocol, host, hostname });
  it('is the origin of a name or an address another device can reach, port kept, nothing else', () => {
    expect(at('https:', 'box.tail1234.ts.net')).toBe('https://box.tail1234.ts.net');
    expect(at('https:', '192.168.1.5:7443')).toBe('https://192.168.1.5:7443');
    expect(at('http:', '[fd7a:115c:a1e0::1]:7443', '[fd7a:115c:a1e0::1]')).toBe('http://[fd7a:115c:a1e0::1]:7443');
  });
  it('is nothing on this machine\'s own names, in a desktop webview or with no page', () => {
    for (const host of ['localhost:7443', '127.0.0.1:7443', 'app.localhost', '0.0.0.0:7443']) expect(at('https:', host), host).toBeUndefined();
    expect(openAddress({ protocol: 'https:', host: '[::1]:7443', hostname: '[::1]' })).toBeUndefined();
    expect(at('tauri:', 'localhost')).toBeUndefined();
    expect(openAddress(undefined)).toBeUndefined();
  });
});
