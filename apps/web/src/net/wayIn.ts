// ADR-0067 Amendment A, A6: a window opened at a way in (a `tailscale serve` name, a proxy's or tunnel's public name) cannot reach the
// hub's own ports and must not hand its name to a joining machine, which connects to the hub directly with its own CA.
import { createContext } from 'react';

/** The names the hub is reachable at through a way in, provided once by the signed-in window (`GET /api/sessions`, `publicNames`). */
export const PublicNames = createContext<readonly string[]>([]);

const hostOf = (name: string): string => {
  const bracket = /^\[([^\]]+)\]/.exec(name);
  if (bracket?.[1] !== undefined) return bracket[1].toLowerCase();
  const colon = name.indexOf(':');
  // Bare IPv6 (e.g. window.location.hostname) has multiple colons and no :port suffix.
  if (colon >= 0 && name.indexOf(':', colon + 1) >= 0) return name.toLowerCase();
  return name.replace(/:\d+$/, '').toLowerCase();
};

/**
 * Whether `host` (a page's `host` or `hostname`) is a way in: one of the hub's public names (the port ignored), or a tailnet name,
 * which `tailscale serve` gives the page even when the hub lists no names.
 */
export function viaWayIn(host: string, names: readonly string[]): boolean {
  const h = hostOf(host);
  if (!h) return false;
  return h.endsWith('.ts.net') || names.some((n) => hostOf(n) === h);
}
