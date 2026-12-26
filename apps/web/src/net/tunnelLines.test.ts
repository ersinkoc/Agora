import { describe, expect, it } from 'vitest';
import { tunnelLines } from './tunnelLines';

const at = (addr: string) => ({ addr, beyondLoopback: false, public: false });
describe('the lines for cloudflared', () => {
  it('lead the name to the hub on loopback, at its own port, and everything else nowhere', () => {
    expect(tunnelLines('agora.example.com', at('127.0.0.1:7443'))).toBe(`ingress:
  - hostname: agora.example.com
    service: https://127.0.0.1:7443
    originRequest:
      noTLSVerify: true
  - service: http_status:404`);
  });
  it('take the loopback address of a hub that listens everywhere', () => {
    expect(tunnelLines('a.example.com', at('0.0.0.0:8443'))).toContain('service: https://127.0.0.1:8443\n');
    expect(tunnelLines('a.example.com', at('[::]:8443'))).toContain('service: https://[::1]:8443\n');
    expect(tunnelLines('a.example.com', at('[::1]:8443'))).toContain('service: https://[::1]:8443\n');
  });
  it('are not given where a connector on that machine would not reach the hub on loopback', () => {
    for (const listen of [undefined, at('192.0.2.7:7443'), at('hub.example.com:7443'), at('127.0.0.1'), at('')]) expect(tunnelLines('a.example.com', listen)).toBeUndefined();
    expect(tunnelLines('', at('127.0.0.1:7443'))).toBeUndefined();
  });
});
