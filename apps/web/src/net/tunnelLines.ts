// ADR-0067 Amendment A4: the part of `cloudflared`'s own settings that leads a public name to the hub on the same machine. Lines to copy
// only: Agora runs no `cloudflared` and holds none of its credentials (docs/guides/remote-hub.md, part C).
import type { Reach } from './hubReach';

/**
 * The lines for `host`, or `undefined` when a connector on that machine would not reach the hub at its loopback address (it listens on
 * another address only, or its address is not known). `noTLSVerify`: the hub's certificate is its own, and the way there never leaves
 * the machine.
 */
export function tunnelLines(host: string, listen: Reach['listen']): string | undefined {
  const m = /^(127\.0\.0\.1|0\.0\.0\.0|\[::1\]|\[::\]):(\d{1,5})$/.exec(listen?.addr ?? '');
  if (!m || !host) return undefined;
  const at = m[1]?.startsWith('[') ? '[::1]' : '127.0.0.1';
  return `ingress:
  - hostname: ${host}
    service: https://${at}:${m[2]}
    originRequest:
      noTLSVerify: true
  - service: http_status:404`;
}
