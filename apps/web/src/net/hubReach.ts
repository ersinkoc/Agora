// ADR-0067 Amendment A, A2: how the hub can be reached, as `GET /api/reach` says it to a signed-in owner (nobody else is answered).
export type TailscaleState = 'ok' | 'not_installed' | 'logged_out' | 'no_name' | 'error';
export interface Reach {
  passwordSet: boolean;
  listen?: { addr: string; beyondLoopback: boolean; public: boolean };
  tailscale: { state: TailscaleState; name: string };
  serve?: { name: string; port: number };
  foreignServe: boolean;
  funnel: boolean;
  /** `header`: the header the record names (ADR-0067 Amendment B: a window's off signs exactly it); empty when none is known. */
  proxy: { state: 'off' | 'on' | 'damaged'; hosts: string[]; header: string };
  names: string[];
  /** ADR-0067 Amendment A3: the machine that runs this Agora takes a signed turn on or off of Tailscale access from this window. */
  fromWindow: boolean;
  /** ADR-0067 Amendment B: that machine takes a signed public name of a proxy from this window (`remote.proxy.v1`); never inferred from `fromWindow`. */
  proxyFromWindow: boolean;
}

const STATES: readonly string[] = ['ok', 'not_installed', 'logged_out', 'no_name', 'error'];
const strings = (v: unknown): string[] | undefined => Array.isArray(v) && v.length <= 32 && v.every((s) => typeof s === 'string' && s.length <= 255) ? v as string[] : undefined;

/** The answer as the window uses it; `undefined` for anything of another shape, a refusal or no answer. */
export async function loadReach(token: string, fetcher: typeof fetch = fetch): Promise<Reach | undefined> {
  try {
    const r = await fetcher('/api/reach', { headers: { accept: 'application/json', authorization: `Bearer ${token}` } });
    if (!r.ok) return undefined;
    const b = await r.json() as Record<string, any>;
    const ts = b.tailscale, px = b.proxy, l = b.listen, sv = b.serve;
    const names = strings(b.names), hosts = strings(px?.hosts);
    if (typeof b.passwordSet !== 'boolean' || typeof b.foreignServe !== 'boolean' || typeof b.funnel !== 'boolean' || !names || !hosts
      || !STATES.includes(ts?.state) || typeof ts?.name !== 'string' || !['off', 'on', 'damaged'].includes(px?.state)) return undefined;
    if (l && (typeof l.addr !== 'string' || typeof l.beyondLoopback !== 'boolean' || typeof l.public !== 'boolean')) return undefined;
    if (sv && (typeof sv.name !== 'string' || typeof sv.port !== 'number')) return undefined;
    return {
      fromWindow: b.fromWindow === true, proxyFromWindow: b.proxyFromWindow === true,
      passwordSet: b.passwordSet, foreignServe: b.foreignServe, funnel: b.funnel, names, proxy: { state: px.state, hosts, header: typeof px.header === 'string' && px.header.length <= 64 ? px.header : '' },
      tailscale: { state: ts.state, name: ts.name },
      ...(l ? { listen: { addr: l.addr, beyondLoopback: l.beyondLoopback, public: l.public } } : {}),
      ...(sv ? { serve: { name: sv.name, port: sv.port } } : {}),
    };
  } catch {
    return undefined;
  }
}

/**
 * The page's own address when another device could open it: nothing on this machine's own names (`localhost`, a loopback address),
 * where a code would lead a phone nowhere. The address only: no path, no token, no code.
 */
export function openAddress(loc: Pick<Location, 'protocol' | 'host' | 'hostname'> | undefined = typeof window === 'undefined' ? undefined : window.location): string | undefined {
  if (!loc || !/^https?:$/.test(loc.protocol)) return undefined;
  const h = loc.hostname.replace(/^\[|\]$/g, '').toLowerCase();
  if (!h || h === 'localhost' || h.endsWith('.localhost') || h === '::1' || /^127\./.test(h) || h === '0.0.0.0') return undefined;
  return `${loc.protocol}//${loc.host}`;
}
