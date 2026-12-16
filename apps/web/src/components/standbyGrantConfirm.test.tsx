// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

describe('TakeOverConfirm submit guard', () => {
  afterEach(() => {
    vi.resetModules();
    vi.restoreAllMocks();
    document.body.innerHTML = '';
  });

  it('ignores duplicate confirm click while access.set is in flight and unlocks on rejection', async () => {
    let rejectSet!: (e: Error) => void;
    const set = vi.fn(() => new Promise<string | undefined>((_res, rej) => { rejectSet = rej; }));
    vi.doMock('../net/standbyGrant', async () => {
      const actual = await vi.importActual<typeof import('../net/standbyGrant')>('../net/standbyGrant');
      return { ...actual, useTakeOverAccess: () => ({ set }) };
    });

    const { TakeOverConfirm } = await import('./StandbyGrant');
    const host = document.createElement('div');
    document.body.appendChild(host);
    const root = createRoot(host);
    const machine = { id: 'm1', name: 'Node 1' } as never;
    await act(async () => { root.render(<TakeOverConfirm ask={{ machine, allow: true }} onClose={() => {}} />); });

    const confirmBtn = () => [...document.body.querySelectorAll('[data-take-over-confirm] button')]
      .find((b) => !b.hasAttribute('data-take-over-cancel')) as HTMLButtonElement;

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
