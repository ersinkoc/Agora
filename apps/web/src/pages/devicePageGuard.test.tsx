// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { act, createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { DevicePage } from './DevicePage';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it('offers the same terminal step before the direct device key, with a reversible path hint', async () => {
  const box = document.createElement('div');
  const root = createRoot(box);
  const binary = 'C:\\Users\\Person\\Downloads\\agora.exe';
  try {
    await act(async () => root.render(<DevicePage hubOwner only="devices"
      device={{ id: 'dev-self', keys: {} as CryptoKeyPair, publicKeyHex: '04' }}
      machines={[{ id: 'm', name: 'Box', online: true, os: 'windows', binary, agentsRunning: 0, lastSeenMs: 0 }]} />));
    const step = box.querySelector('[data-trust-terminal]')!;
    expect(step.textContent).toContain('.\\agora.exe node trust --from-hub');
    expect(step.querySelector('p')?.textContent).toContain('Downloads');
    const path = step.querySelector('details')!;
    expect(path.open).toBe(false);
    path.querySelector('summary')!.click();
    expect(path.open).toBe(true);
    expect(path.textContent).toContain(binary);
    path.querySelector('summary')!.click();
    expect(path.open).toBe(false);
    await act(async () => root.render(<DevicePage only="devices" hubOwner={false}
      device={{ id: 'dev-self', keys: {} as CryptoKeyPair, publicKeyHex: '04' }}
      machines={[{ id: 'm', name: 'Box', online: true, os: 'windows', binary, agentsRunning: 0, lastSeenMs: 0 }]} />));
    expect(box.querySelector('[data-trust-terminal]')).toBeNull();
    expect(box.querySelector('.codebox')?.textContent).toBe('agora node trust dev-self 04');
  } finally { act(() => root.unmount()); }
});

describe('DevicePage remove guard (F516967)', () => {
  it('blocks synchronous double-click on ConfirmDialog confirm and allows retry after failure', async () => {
    let resolveRemove!: (ok: boolean) => void;
    const onRemove = vi.fn(() => new Promise<boolean>((r) => { resolveRemove = r; }));

    const container = document.createElement('div');
    document.body.appendChild(container);
    const root = createRoot(container);

    await act(async () => {
      root.render(createElement(DevicePage, {
        device: { id: 'dev-self', keys: {} as CryptoKeyPair, publicKeyHex: '04' },
        only: 'devices',
        trustedOn: ['m1'],
        others: [{
          id: 'dev-other',
          name: 'Other Laptop',
          fingerprint: 'abcd-1234-ef56',
          lastUsedMs: 0,
          trustedOn: [],
          waiting: false,
          removed: false,
        }],
        onRemove,
      }));
    });

    const getRemoveBtn = () => Array.from(container.querySelectorAll('button')).find(
      (b) => b.getAttribute('aria-label')?.includes('Other Laptop'),
    ) as HTMLButtonElement;

    await act(async () => {
      getRemoveBtn().focus();
      getRemoveBtn().click();
    });

    const getConfirmBtn = () => {
      const btns = Array.from(document.body.querySelectorAll('button')).filter(
        (b) => !container.contains(b),
      ) as HTMLButtonElement[];
      return btns[btns.length - 1]!;
    };

    await act(async () => {
      const btn = getConfirmBtn();
      btn.click();
      btn.click();
    });

    expect(onRemove).toHaveBeenCalledTimes(1);
    expect(getRemoveBtn().disabled).toBe(true);
    await vi.waitFor(() => expect(document.activeElement).toBe(getRemoveBtn().closest('ul')));

    await act(async () => {
      resolveRemove(false);
    });

    await act(async () => {
      getRemoveBtn().click();
    });
    await act(async () => {
      getConfirmBtn().click();
    });

    expect(onRemove).toHaveBeenCalledTimes(2);
    await act(async () => {
      resolveRemove(true);
    });

    await act(async () => {
      root.unmount();
    });
    container.remove();
  });
});
