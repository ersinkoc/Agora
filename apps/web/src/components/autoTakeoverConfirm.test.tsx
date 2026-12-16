// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('AutoTakeoverDialog submit guard', () => {
  afterEach(() => {
    vi.resetModules();
    vi.restoreAllMocks();
    document.body.innerHTML = '';
  });

  it('ignores duplicate confirm click while access.set is in flight and unlocks on rejection', async () => {
    let rejectSet!: (e: Error) => void;
    const set = vi.fn(() => new Promise<string | undefined>((_res, rej) => { rejectSet = rej; }));
    vi.doMock('../net/autoTakeover', async () => {
      const actual = await vi.importActual<typeof import('../net/autoTakeover')>('../net/autoTakeover');
      return { ...actual, useAutoTakeover: () => ({ access: { set }, record: undefined }) };
    });

    const { AutoTakeoverDialog } = await import('./AutoTakeover');
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    const machines = [
      { id: 'm1', name: 'Node 1', canTakeOver: true, roles: ['node'] },
      { id: 'm2', name: 'Node 2', canTakeOver: true, roles: ['node'] },
    ] as never;
    await act(async () => { root.render(<AutoTakeoverDialog machines={machines} now={1000} off onClose={() => {}} />); });

    const confirmBtn = () => [...document.body.querySelectorAll('[data-auto-takeover-dialog] button')]
      .find((b) => !b.hasAttribute('data-auto-takeover-cancel')) as HTMLButtonElement;

    await act(async () => {
      confirmBtn().click();
      confirmBtn().click();
    });
    expect(set).toHaveBeenCalledTimes(1);
    expect(confirmBtn().disabled).toBe(true);

    await act(async () => { rejectSet(new Error('offline')); });
    expect(confirmBtn().disabled).toBe(false);

    act(() => root.unmount());
    host.remove();
  });
});
