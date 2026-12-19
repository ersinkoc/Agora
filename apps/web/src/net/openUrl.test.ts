// ADR-0196 (B): what a window keeps of an agent's open, and the only address its Open follows.
import { describe, expect, it } from 'vitest';
import { applyOffer, MAX_OFFERS, offerText, takenLink, type OpenUrlOffer } from './openUrl';

const wire = (extra: Record<string, unknown> = {}) => ({
  agentId: 'a1', offerId: 'o-1', scheme: 'https', host: 'auth.example.com', port: 443, path: '/authorize', loopback: false,
  callbackPort: 0, expiresAtMs: 600_000, ...extra,
});

describe('an offer a machine sent', () => {
  it('is kept with its machine, and a renewal replaces the offer it renews', () => {
    const one = applyOffer([], 'laptop', wire(), 10);
    expect(one).toEqual([{
      node: 'laptop', agentId: 'laptop/a1', offerId: 'o-1', scheme: 'https', host: 'auth.example.com', port: 443, path: '/authorize',
      loopback: false, callbackPort: 0, expiresAtMs: 600_000, atMs: 10,
    }]);
    const renewed = applyOffer(one, 'laptop', wire({ expiresAtMs: 900_000 }), 20);
    expect(renewed.map((o) => [o.offerId, o.expiresAtMs, o.atMs])).toEqual([['o-1', 900_000, 20]]);
    // The same offer id on another machine, or for another agent, is another offer.
    expect(applyOffer(renewed, 'box', wire(), 30).map((o) => o.node)).toEqual(['laptop', 'box']);
    expect(applyOffer(renewed, 'laptop', wire({ agentId: 'a2' }), 30).map((o) => o.agentId)).toEqual(['laptop/a1', 'laptop/a2']);
  });

  it('is dropped when it is not an offer, and its words are kept short and plain', () => {
    for (const bad of [
      wire({ scheme: 'javascript' }), wire({ host: '' }), wire({ offerId: '' }), wire({ agentId: 'other/a1' }), wire({ port: 0 }),
      wire({ port: 70_000 }), wire({ offerId: 'x'.repeat(65) }),
    ]) expect(applyOffer([], 'laptop', bad, 1)).toEqual([]);
    expect(applyOffer([], 'laptop', undefined, 1)).toEqual([]);
    const [o] = applyOffer([], 'laptop', wire({ path: `/a\u202e${'b'.repeat(300)}`, callbackPort: 99_999 }), 1);
    expect(o?.path.length).toBe(120);
    expect(o?.path).not.toContain('\u202e');
    expect(o?.callbackPort).toBe(0);
  });

  it('keeps the newest offers when there are many', () => {
    let list: OpenUrlOffer[] = [];
    for (let i = 0; i < MAX_OFFERS + 5; i++) list = applyOffer(list, 'laptop', wire({ offerId: `o-${i}` }), i);
    expect(list.length).toBe(MAX_OFFERS);
    expect(list[0]?.offerId).toBe('o-5');
  });
});

describe('the address the line names', () => {
  it('is the host, a port not the scheme\'s own, and the path', () => {
    const [o] = applyOffer([], 'laptop', wire(), 1);
    expect(offerText(o!)).toBe('auth.example.com/authorize');
    const [local] = applyOffer([], 'laptop', wire({ scheme: 'http', host: '127.0.0.1', port: 5173, path: '/' }), 1);
    expect(offerText(local!)).toBe('127.0.0.1:5173');
    const [six] = applyOffer([], 'laptop', wire({ scheme: 'http', host: '::1', port: 80, path: '/x' }), 1);
    expect(offerText(six!)).toBe('[::1]/x');
  });
});

describe('a local address stays on the offering machine', () => {
  it.each([
    'localhost', 'APP.Localhost.', '127.9.8.7', '0.0.0.0', '::', '::1', '0:0:0:0:0:0:0:0', '0:0:0:0:0:0:0:1',
    '::ffff:127.0.0.1', '::ffff:7f09:807', '0:0:0:0:0:ffff:7fff:ffff', '::ffff:0.0.0.0', '::ffff:0:0',
  ])('keeps %s in Preview even if the machine missed it', (host) => {
    const offer = applyOffer([], 'mac', wire({ host, loopback: false }), 1)[0]!;
    expect(offer.loopback).toBe(true);
    const authority = host.includes(':') ? `[${host}]` : host;
    expect(takenLink({ ...offer, loopback: false }, `https://${authority}/cb`)).toBeUndefined();
  });

  it('respects a machine marking its own address local', () => {
    const offer = applyOffer([], 'mac', wire({ loopback: true }), 1)[0]!;
    expect(offer.loopback).toBe(true);
    expect(takenLink(offer, 'https://auth.example.com/')).toBeUndefined();
  });

  it.each(['localhost.example.com', '127.example.org', '::2', '::7f00:1', '::ffff:192.0.2.1', '2001:db8::1'])(
    'keeps %s non-local', (host) => {
      expect(applyOffer([], 'mac', wire({ host }), 1)[0]!.loopback).toBe(false);
    },
  );
});

describe('the address a take answered', () => {
  const [o] = applyOffer([], 'laptop', wire(), 1);
  it('is opened only on the offer\'s own scheme, host and port', () => {
    expect(takenLink(o!, 'https://auth.example.com/authorize?state=QSECRET7')).toBe('https://auth.example.com/authorize?state=QSECRET7');
    expect(takenLink(o!, 'https://auth.example.com:443/x')).toBe('https://auth.example.com/x');
    for (const other of [
      'http://auth.example.com/authorize', 'https://files.example.com/authorize', 'https://auth.example.com:8443/authorize',
      'https://user:pw@auth.example.com/authorize', 'javascript:alert(1)', '',
    ]) expect(takenLink(o!, other)).toBeUndefined();
    const [six] = applyOffer([], 'laptop', wire({ scheme: 'http', host: '::1', port: 8080 }), 1);
    expect(takenLink(six!, 'http://[::1]:8080/cb')).toBeUndefined();
  });
});

describe('the window\'s view', () => {
  it('keeps the offers its machines sent, each under its machine', async () => {
    const { applyEvent, emptyView } = await import('./view');
    const v = emptyView();
    applyEvent(v, 1, { producerId: 'mac', atMs: 5, body: 'openUrlOffered', openUrlOffered: wire() });
    applyEvent(v, 2, { producerId: 'mac', atMs: 6, body: 'openUrlOffered', openUrlOffered: wire({ expiresAtMs: 700_000 }) });
    applyEvent(v, 3, { producerId: 'linux', atMs: 7, body: 'openUrlOffered', openUrlOffered: wire({ host: 'BAD host', scheme: 'ftp' }) });
    expect(v.openUrlOffers?.map((o) => [o.agentId, o.offerId, o.expiresAtMs, o.atMs])).toEqual([['mac/a1', 'o-1', 700_000, 6]]);
  });
});

describe('the offers More ⋯ says', () => {
  it('are the newest of each agent the window does not show, never a loopback one', async () => {
    const { waitingElsewhere } = await import('./openUrl');
    let list: OpenUrlOffer[] = [];
    list = applyOffer(list, 'laptop', wire({ offerId: 'o-1' }), 10);
    list = applyOffer(list, 'laptop', wire({ offerId: 'o-2', host: 'b.example.com' }), 30);
    list = applyOffer(list, 'laptop', wire({ agentId: 'a2', offerId: 'o-1' }), 20);
    list = applyOffer(list, 'laptop', wire({ agentId: 'a3', offerId: 'o-1', scheme: 'http', host: '127.0.0.1', port: 5173, loopback: true }), 40);
    list = applyOffer(list, 'laptop', wire({ agentId: 'a4', host: '::ffff:127.0.0.1', loopback: false }), 50);
    expect(waitingElsewhere(list, new Set()).map((o) => [o.agentId, o.offerId])).toEqual([['laptop/a1', 'o-2'], ['laptop/a2', 'o-1']]);
    // An agent on screen has its own line: More says nothing of it.
    expect(waitingElsewhere(list, new Set(['laptop/a1'])).map((o) => o.agentId)).toEqual(['laptop/a2']);
    expect(waitingElsewhere([], new Set())).toEqual([]);
  });
});
