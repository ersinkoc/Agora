// ADR-0196 (B): a program an agent runs asked its machine to open an address. The machine offers it here, never opening it there. The
// window keeps what the machine said of it: the host and path (never the query, which can hold a sign-in's code), whether it is the
// machine's own loopback, and when the offer ends. Open asks the machine for the full address (`OpenUrlTake`) and opens it here.
import { visible } from './hidden';
import { safeLink } from '../terminal/links';

export interface OpenUrlOffer {
  node: string;
  /** `<node>/<agent>`. */
  agentId: string;
  offerId: string;
  scheme: 'http' | 'https';
  host: string;
  port: number;
  path: string;
  loopback: boolean;
  /** The port of a sign-in's loopback callback; 0 when none. */
  callbackPort: number;
  /** When the machine forgets the offer, on its own clock. */
  expiresAtMs: number;
  atMs: number;
}

/** How many offers a window keeps (a machine keeps 5 waiting per agent). */
export const MAX_OFFERS = 40;

const num = (v: unknown) => (typeof v === 'number' ? v : Number(v ?? 0) || 0);

type OfferWire = {
  agentId?: string | null; offerId?: string | null; scheme?: string | null; host?: string | null; port?: unknown; path?: string | null;
  loopback?: boolean | null; callbackPort?: unknown; expiresAtMs?: unknown;
};

/** Older nodes can miss a local address. URL normalizes long IPv6 and dotted mapped IPv4
 *  to bracketed hex, so the first mapped word starts with 7f for all of 127/8. */
function loopbackHost(host: string): boolean {
  let name: string;
  try {
    const authority = host.includes(':') ? `[${host}]` : host;
    name = new URL(`http://${authority}/`).hostname.replace(/\.$/, '');
  } catch {
    return false;
  }
  return name === 'localhost' || name.endsWith('.localhost') || name === '0.0.0.0' || /^127(\.\d+){3}$/.test(name)
    || name === '[::]' || name === '[::1]' || name === '[::ffff:0:0]' || /^\[::ffff:7f[0-9a-f]{2}:/.test(name);
}

/** `list` with the offer a machine sent; a renewal (the same machine, agent and offer) replaces the one it renews. Anything that is not
 *  an offer's shape is dropped: a machine's words are shown, so its host and path are kept only as plain, short text. */
export function applyOffer(list: readonly OpenUrlOffer[], producer: string, wire: OfferWire | undefined, atMs: number): OpenUrlOffer[] {
  const scheme = wire?.scheme === 'http' || wire?.scheme === 'https' ? wire.scheme : undefined;
  const port = num(wire?.port);
  const host = visible(String(wire?.host ?? '')).slice(0, 255);
  const offerId = String(wire?.offerId ?? '');
  const agent = String(wire?.agentId ?? '');
  if (!scheme || !host || !offerId || offerId.length > 64 || !agent || agent.includes('/') || port < 1 || port > 65535) return [...list];
  const callback = num(wire?.callbackPort);
  const offer: OpenUrlOffer = {
    node: producer,
    agentId: `${producer}/${agent}`,
    offerId,
    scheme,
    host,
    port,
    path: visible(String(wire?.path ?? '/')).slice(0, 120) || '/',
    loopback: !!wire?.loopback || loopbackHost(host),
    callbackPort: callback >= 1 && callback <= 65535 ? callback : 0,
    expiresAtMs: num(wire?.expiresAtMs),
    atMs,
  };
  const same = (o: OpenUrlOffer) => o.node === offer.node && o.agentId === offer.agentId && o.offerId === offer.offerId;
  return [...list.filter((o) => !same(o)), offer].slice(-MAX_OFFERS);
}

/** How the line names the address: the host (an IPv6 one in brackets), its port when not the scheme's own, and the path. */
export function offerText(o: OpenUrlOffer): string {
  const host = o.host.includes(':') ? `[${o.host}]` : o.host;
  const port = (o.scheme === 'https' && o.port === 443) || (o.scheme === 'http' && o.port === 80) ? '' : `:${o.port}`;
  return `${host}${port}${o.path === '/' ? '' : o.path}`;
}

/** The address a take answered, when it is one this window opens: a plain web address on the offer's own host and port. Anything else
 *  (another scheme, another host, a password) is never opened. */
export function takenLink(o: OpenUrlOffer, url: string): string | undefined {
  if (o.loopback) return undefined;
  const href = safeLink(url);
  if (!href) return undefined;
  const u = new URL(href);
  const port = Number(u.port) || (u.protocol === 'https:' ? 443 : 80);
  const host = u.hostname.replace(/^\[|\]$/g, '');
  if (u.protocol !== `${o.scheme}:` || host !== o.host || port !== o.port || loopbackHost(host)) return undefined;
  return href;
}

/** ADR-0196 (C): the offers that wait on agents this window does not show (`visible`: the agents drawn now), the newest of each agent first. A loopback offer is left out:
 *  its Preview card already lights More. Read by More ⋯, whose dot and rows lead to the agent, where the pane's line has Open. */
export function waitingElsewhere(offers: readonly OpenUrlOffer[], visible: ReadonlySet<string>): OpenUrlOffer[] {
  const newest = new Map<string, OpenUrlOffer>();
  for (const o of offers) {
    if (o.loopback || visible.has(o.agentId)) continue;
    const seen = newest.get(o.agentId);
    if (!seen || o.atMs > seen.atMs) newest.set(o.agentId, o);
  }
  return [...newest.values()].sort((a, b) => b.atMs - a.atMs);
}

/** How many agent rows More lists; the rest are counted on the last. */
export const MORE_ROWS = 3;
