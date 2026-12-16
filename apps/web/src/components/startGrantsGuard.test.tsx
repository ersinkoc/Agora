// @vitest-environment jsdom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { setStartGrantAccess, START_GRANT_CAPABILITY, type StartGrantAccess } from '../net/startGrant';
import type { MachineModel } from '../net/view';
import { StartGrantConfirm, StartGrantDialog } from './StartGrants';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const machine: MachineModel = {
  id: 'n1',
  name: 'alpha',
  os: 'linux',
  online: true,
  agentsRunning: 0,
  lastSeenMs: 0,
  capabilities: [START_GRANT_CAPABILITY],
};

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((r, rej) => { resolve = r; reject = rej; });
  return { promise, resolve, reject };
}

describe('StartGrants double-click guard (F516962)', () => {
  let host: HTMLElement;
  let root: Root;

  beforeEach(() => {
    setLanguage('en');
    host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
  });

  afterEach(() => {
    act(() => root.unmount());
    host.remove();
    setStartGrantAccess(undefined);
    document.body.replaceChildren();
    vi.restoreAllMocks();
  });

  it('prevents duplicate access.end / access.set calls on double-click and recovers on error', async () => {
    const end1 = deferred<string | undefined>();
    const endSpy = vi.fn(() => end1.promise);
    const set1 = deferred<string | undefined>();
    const setSpy = vi.fn(() => set1.promise);
    const access: StartGrantAccess = {
      projects: () => [{ projectId: 'p1', name: 'Proj', path: '/work/proj' }],
      kinds: async () => [{ kind: 'codex', name: 'Codex' }],
      list: async () => [],
      set: setSpy,
      end: endSpy,
      stopStarted: async () => undefined,
    };
    setStartGrantAccess(access);

    await act(async () => {
      root.render(<StartGrantConfirm ask={{ what: 'end', machine, projectId: 'p1', running: 0 }} onClose={() => {}} onDone={() => {}} />);
    });
    const confirmBtn = () => document.body.querySelector('[data-start-grant-end] button:last-of-type') as HTMLButtonElement;
    await act(async () => {
      confirmBtn().click();
      confirmBtn().click();
    });
    expect(endSpy).toHaveBeenCalledTimes(1);

    await act(async () => { end1.reject(new Error('network')); });
    expect(confirmBtn().disabled).toBe(false);

    await act(async () => {
      root.render(<StartGrantDialog ask={{ what: 'set', machine, projectId: 'p1' }} onClose={() => {}} onDone={() => {}} />);
    });
    for (let i = 0; i < 4; i++) await act(async () => { await Promise.resolve(); });
    const btns = [...document.body.querySelectorAll('[data-start-grant-dialog] button')];
    const saveBtn = btns[btns.length - 1] as HTMLButtonElement;
    await act(async () => {
      saveBtn.click();
      saveBtn.click();
    });
    expect(setSpy).toHaveBeenCalledTimes(1);
    await act(async () => { set1.resolve(undefined); });
  });
});
