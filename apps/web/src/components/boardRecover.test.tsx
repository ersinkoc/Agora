// @vitest-environment jsdom
// ADR-0039 Amendment E point 6 and its note: the Board panel of a shared board the hub cannot read offers its owner the download and,
// after a checked download, a new board; nothing shows for a board that reads, or for anyone but the owner.
import { BoardNoticeContext, BoardRecoverContext } from './boardContexts';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { boardNoticeApi, type BoardNoticeApi, type BoardRecoverApi, type Fetched, type ResetDone, type SavedCopy } from '../net/boardRecover';
import { BoardRecoverNotice, BoardUnreadableNotice, asksRecovery } from './BoardRecover';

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

  it('keeps focus in the recovery notice while both controls are disabled', async () => {
    await show(fake({ reset: () => new Promise<ResetDone>(() => {}) }).api);
    await click(button(/Download the saved copy/));
    const opener = button(/Start a new board/)!;
    opener.focus();
    await click(opener);
    await click(button(/^Start the new board$/));
    expect(opener.disabled).toBe(true);
    await vi.waitFor(() => expect(document.activeElement).toBe(host.querySelector('[data-board-recover]')));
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

// ADR-0039 Amendment F (t-6750): a member, a viewer or a scoped owner sees that the board could not be read, with no buttons.
describe('the notice for a person who cannot recover the board', () => {
  const show2 = async (api: BoardNoticeApi | undefined) => {
    await act(async () => {
      root.render(<BoardNoticeContext.Provider value={api}><BoardUnreadableNotice projectId="p1" /></BoardNoticeContext.Provider>);
    });
  };

  it('says the board could not be read and that the owner can recover it, and offers no button', async () => {
    const asked: string[] = [];
    await show2({ unreadable: async (p) => { asked.push(p); return true; } });
    const text = host.textContent ?? '';
    expect(text).toContain("This board's saved copy could not be read");
    expect(text).toContain('The owner can recover it.');
    expect(host.querySelectorAll('button')).toHaveLength(0);
    expect(asked).toEqual(['p1']);
  });

  it('shows nothing for a board that reads, an older hub or an answer that did not come', async () => {
    await show2({ unreadable: async () => false });
    expect(host.textContent).toBe('');
    await show2(undefined);
    expect(host.textContent).toBe('');
    await show2({ unreadable: async () => { throw new Error('link lost'); } });
    expect(host.textContent).toBe('');
  });
});

describe('the existence-only question', () => {
  const command = (code?: string) => vi.fn(async () => { if (code) throw Object.assign(new Error(code), { code }); return {}; });
  it('is offered with the notice word and never beside the owner\'s recovery word', () => {
    expect(boardNoticeApi(command(), ['board.recover.notice.v1'])).toBeDefined();
    expect(boardNoticeApi(command(), [])).toBeUndefined();
    expect(boardNoticeApi(command(), ['board.recover.notice.v1', 'board.recover.v1'])).toBeUndefined();
  });
  it('is true only for board.unavailable, and sends STATUS for the project', async () => {
    const unavailable = command('board.unavailable');
    expect(await boardNoticeApi(unavailable, ['board.recover.notice.v1'])!.unreadable('p1')).toBe(true);
    expect(unavailable).toHaveBeenCalledWith('', { boardRecover: { projectId: 'p1', action: 3 } });
    for (const code of ['board.recover_not_needed', 'auth.forbidden', 'internal']) {
      expect(await boardNoticeApi(command(code), ['board.recover.notice.v1'])!.unreadable('p1')).toBe(false);
    }
    expect(await boardNoticeApi(command(), ['board.recover.notice.v1'])!.unreadable('p1')).toBe(false);
  });

  it('ignores rapid double-click on Download before re-render (F516938)', async () => {
    const download = vi.fn(() => new Promise<never>(() => {}));
    await show(fake({ download }).api);
    const btn = [...host.querySelectorAll('button')].find((b) => /Download/i.test(b.textContent ?? '')) as HTMLButtonElement;
    act(() => {
      btn.click();
      btn.click();
    });
    expect(download).toHaveBeenCalledTimes(1);
  });
});
