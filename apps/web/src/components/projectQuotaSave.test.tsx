// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ProjectQuotaDialog } from './ProjectQuota';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('ProjectQuotaDialog save guard', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('ignores duplicate save click while save is in flight', async () => {
    let resolveSaveGet!: (v: { share: boolean; routes: string[]; signedBy: string; signedAt: number }) => void;
    let getCalls = 0;
    const access = {
      get: vi.fn(() => {
        getCalls++;
        if (getCalls === 1) return Promise.resolve({ share: false, routes: [], signedBy: 'dev', signedAt: 1 });
        return new Promise<{ share: boolean; routes: string[]; signedBy: string; signedAt: number }>((r) => { resolveSaveGet = r; });
      }),
      set: vi.fn(async () => ({ share: true, routes: [], signedBy: 'dev', signedAt: 2 })),
    };

    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    await act(async () => { root.render(<ProjectQuotaDialog access={access} projectId="p1" name="Proj" onClose={() => {}} />); });

    const toggle = document.body.querySelector<HTMLButtonElement>('[data-project-quota] button[role="switch"]')!;
    await act(async () => { toggle.click(); });

    const saveBtn = document.body.querySelector<HTMLButtonElement>('[data-project-quota-save]')!;
    await act(async () => {
      saveBtn.click();
      saveBtn.click();
    });
    expect(getCalls - 1).toBe(1);

    resolveSaveGet({ share: false, routes: [], signedBy: 'dev', signedAt: 1 });
    await act(async () => { await Promise.resolve(); await Promise.resolve(); });
    expect(access.set).toHaveBeenCalledTimes(1);

    act(() => root.unmount());
    host.remove();
  });
});
