import { describe, expect, it } from 'vitest';
import { manualAddress, RELEASES_ADDRESS } from './manualLink';

describe('manualAddress', () => {
  it('opens the release page of the hub version', () => {
    expect(manualAddress('0.3.86')).toBe(`${RELEASES_ADDRESS}/tag/v0.3.86`);
    expect(manualAddress('0.3.87-preview.2')).toBe(`${RELEASES_ADDRESS}/tag/v0.3.87-preview.2`);
  });
  it('opens the newest release for a version that names none', () => {
    for (const v of [undefined, '', '0.0.0-dev', '0.3.86+local', 'x/../y', '0.3.86 ']) expect(manualAddress(v)).toBe(`${RELEASES_ADDRESS}/latest`);
  });
  it('is an https address', () => {
    expect(RELEASES_ADDRESS.startsWith('https://')).toBe(true);
  });
});
