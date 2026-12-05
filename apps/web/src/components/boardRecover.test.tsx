// @vitest-environment jsdom
// ADR-0039 Amendment E point 6 and its note: the Board panel of a shared board the hub cannot read offers its owner the download and,
// after a checked download, a new board; nothing shows for a board that reads, or for anyone but the owner.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import type { BoardRecoverApi, Fetched, SavedCopy } from '../net/boardRecover';
import { BoardRecoverContext, BoardRecoverNotice, asksRecovery } from './BoardRecover';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => {
  setLanguage('en');
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  URL.createObjectURL = vi.fn(() => 'blob:x');
  URL.revokeObjectURL = vi.fn();
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  document.body.innerHTML = '';
});

const SHA = 'a'.repeat(64);
const saved: SavedCopy = { totalBytes: 3, sha256: SHA };

function fake(over: Partial<BoardRecoverApi> = {}) {
  const calls: string[] = [];
  const api: BoardRecoverApi = {
    status: async () => { calls.push('status'); return saved; },
    download: async (): Promise<Fetched> => { calls.push('download'); return { kind: 'done', bytes: new Uint8Array([1, 2, 3]), sha256: SHA }; },
    reset: async (_p, sha) => { calls.push(`reset ${sha}`); return { keptCopies: 2, setAsideAtMs: 5 }; },
    ...over,
  };
  return { api, calls };
}

async function show(api: BoardRecoverApi | undefined) {
  await act(async () => {
    root.render(<BoardRecoverContext.Provider value={api}><BoardRecoverNotice projectId="p1" project="Shop" /></BoardRecoverContext.Provider>);
  });
}

const button = (name: RegExp) => [...document.querySelectorAll('button')].find(b => name.test(b.textContent ?? ''));
const click = async (b: HTMLButtonElement | undefined) => { await act(async () => { b?.click(); }); };

describe('the recovery notice', () => {
  it('is asked for on every hub board, a one-machine project the window does not take for shared included, never a local one', () => {
    expect(asksRecovery({ writer: undefined })).toBe(true);
    // One folder, its machine offline, no task readable: the window's `shared` is false, the hub may still keep it refused.
    expect(asksRecovery({ projectId: 'p', project: 'p', folders: [{ nodeId: 'n1', machine: 'n1' }], tasks: [], leases: [], shared: false } as never)).toBe(true);
    expect(asksRecovery({ writer: { id: 'n1', name: 'laptop' } })).toBe(false);
  });

  it('shows nothing without the capability, or for a board that reads', async () => {
    await show(undefined);
    expect(host.querySelector('[data-board-recover]')).toBeNull();
    const { api } = fake({ status: async () => undefined });
    await show(api);
    expect(host.querySelector('[data-board-recover]')).toBeNull();
  });

  it('starts a new board only after a checked download, with that download\'s hash, once confirmed', async () => {
    const { api, calls } = fake();
    await show(api);
    expect(host.textContent).toContain('could not be read');
    const start = button(/Start a new board/);
    expect(start?.disabled).toBe(true);
    await click(button(/Download the saved copy/));
    expect(URL.createObjectURL).toHaveBeenCalledOnce();
    expect(start?.disabled).toBe(false);
    await click(start);
    expect(calls).not.toContain(`reset ${SHA}`);
    await click(button(/^Start the new board$/));
    expect(calls).toEqual(['status', 'download', `reset ${SHA}`]);
    expect(host.textContent).toContain('2 saved copies');
    expect(button(/Download the saved copy/)).toBeUndefined();
  });

  it('asks again when the record changed under the window, and never sets aside what was not downloaded', async () => {
    const statuses: SavedCopy[] = [saved, { totalBytes: 4, sha256: 'b'.repeat(64) }];
    const { api, calls } = fake({
      status: async () => { calls.push('status'); return statuses.shift(); },
      download: async () => ({ kind: 'done', bytes: new Uint8Array([9]), sha256: 'b'.repeat(64) }),
    });
    await show(api);
    await click(button(/Download the saved copy/));
    expect(calls).toEqual(['status', 'status']);
    expect(host.querySelector('[data-recover-said="board-recover-changed"]')).not.toBeNull();
    expect(button(/Start a new board/)?.disabled).toBe(true);
  });

  it('says a refused reset in its own words', async () => {
    const { api } = fake({ reset: async () => { throw { code: 'auth.forbidden' }; } });
    await show(api);
    await click(button(/Download the saved copy/));
    await click(button(/Start a new board/));
    await click(button(/^Start the new board$/));
    expect(host.querySelector('[data-recover-said="board-recover-forbidden"]')).not.toBeNull();
  });
});
