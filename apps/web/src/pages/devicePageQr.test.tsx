/**
 * @vitest-environment jsdom
 * @vitest-environment-options {"url":"https://agora.example.test:8443/settings?token=test-token#/device"}
 */
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { writeClipboardText } from '../net/clipboard';
import { qrPath } from '../net/qr';
import { DevicePage } from './DevicePage';

vi.mock('../net/clipboard', () => ({ writeClipboardText: vi.fn(async () => {}) }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it('offers only the current origin as a device QR in the owner’s Devices and trust settings', async () => {
  const container = document.createElement('div');
  const root = createRoot(container);
  const card = () => container.querySelector('#settings-add-device');
  try {
    await act(async () => root.render(<DevicePage device={undefined} only="devices" />));
    expect(card()).toBeNull();
    await act(async () => root.render(<DevicePage device={undefined} only="sign-in" hubOwner />));
    expect(card()).toBeNull();
    await act(async () => root.render(<DevicePage device={undefined} only="devices" hubOwner />));

    const origin = 'https://agora.example.test:8443';
    expect(card()?.textContent).toContain(origin);
    await vi.waitFor(() => {
      expect(card()?.querySelector('[data-qr] path')?.getAttribute('d')).toBe(qrPath(origin)?.d);
    });
    await act(async () => { card()?.querySelector('button')?.click(); });
    expect(writeClipboardText).toHaveBeenCalledExactlyOnceWith(origin);
  } finally {
    await act(async () => root.unmount());
  }
});
