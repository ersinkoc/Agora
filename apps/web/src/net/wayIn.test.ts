import { describe, expect, it } from 'vitest';
import { viaWayIn } from './wayIn';

// ADR-0067 Amendment A, A6: which page names are a way in (the hub's public names, a tailnet name) and which are the hub's own address.
describe('viaWayIn', () => {
  it('knows a tailnet name even when the hub lists no public name', () => {
    expect(viaWayIn('mac.tail1234.ts.net', [])).toBe(true);
    expect(viaWayIn('mac.tail1234.ts.net:8443', [])).toBe(true);
    expect(viaWayIn('MAC.TAIL1234.TS.NET', [])).toBe(true);
  });
  it('knows a public name the hub lists, with or without a port on either side', () => {
    expect(viaWayIn('agora.example.com', ['agora.example.com'])).toBe(true);
    expect(viaWayIn('agora.example.com:443', ['agora.example.com'])).toBe(true);
    expect(viaWayIn('agora.example.com', ['agora.example.com:8443'])).toBe(true);
    expect(viaWayIn('[2001:db8::1]:7443', ['[2001:db8::1]'])).toBe(true);
    expect(viaWayIn('2001:db8::1', ['[2001:db8::1]'])).toBe(true);
    expect(viaWayIn('2001:db8::1', ['2001:db8::2'])).toBe(false);
  });
  it('treats the hub\'s own address, localhost and a name nobody listed as direct', () => {
    expect(viaWayIn('192.168.1.5:7443', ['agora.example.com'])).toBe(false);
    expect(viaWayIn('localhost:7443', [])).toBe(false);
    expect(viaWayIn('agora.example.com', [])).toBe(false);
    expect(viaWayIn('notts.net', [])).toBe(false);
    expect(viaWayIn('', ['agora.example.com'])).toBe(false);
  });
});
