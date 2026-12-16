// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { describe, expect, it, vi } from 'vitest';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const mocks = vi.hoisted(() => ({
  askToSignIn: vi.fn(),
  pollApproval: vi.fn(),
  cancelApproval: vi.fn(),
}));

vi.mock('./session', () => ({
  NO_PASSWORD: undefined,
  askToSignIn: mocks.askToSignIn,
  browserName: () => 'TestBrowser',
  cancelApproval: mocks.cancelApproval,
  pollApproval: mocks.pollApproval,
  readCode: () => ({ code: undefined, rest: '' }),
  rememberToken: vi.fn(),
  signIn: vi.fn(),
  signInFromLink: vi.fn(),
}));

vi.mock('./useSignInInfo', () => ({
  useSignInInfo: () => [{ password: false, passkey: false, ask: true }, vi.fn()],
}));

import { useSignInFlow, type SignInFlow } from './useSignInFlow';

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => { resolve = r; });
  return { promise, resolve };
}

function mountFlow() {
  let latest!: SignInFlow;
  function Probe() {
    latest = useSignInFlow(undefined, () => {});
    return null;
  }
  const host = document.createElement('div');
  const root = createRoot(host);
  act(() => { root.render(<Probe />); });
  return { get: () => latest, unmount: () => act(() => { root.unmount(); }) };
}

describe('useSignInFlow', () => {
  it('cancels an in-flight askOwner approval when unmounted or superseded', async () => {
    vi.useFakeTimers();
    try {
      mocks.askToSignIn.mockReset();
      mocks.pollApproval.mockReset();
      mocks.cancelApproval.mockReset();
      const gate = deferred<{ ok: true; approval: { id: string; number: string } }>();
      mocks.askToSignIn.mockReturnValueOnce(gate.promise);
      const m = mountFlow();
      const pending = m.get().askOwner();
      await act(async () => { await Promise.resolve(); });
      m.unmount();
      await act(async () => {
        gate.resolve({ ok: true, approval: { id: 'stale', number: '2222' } });
        await pending;
      });
      await act(async () => { await vi.advanceTimersByTimeAsync(5000); });
      expect(mocks.cancelApproval).toHaveBeenCalledTimes(1);
      expect(mocks.cancelApproval).toHaveBeenCalledWith({ id: 'stale', number: '2222' });
      expect(mocks.pollApproval).not.toHaveBeenCalled();

      mocks.askToSignIn.mockReset();
      mocks.pollApproval.mockReset();
      mocks.cancelApproval.mockReset();
      const first = deferred<{ ok: true; approval: { id: string; number: string } }>();
      const second = deferred<{ ok: true; approval: { id: string; number: string } }>();
      mocks.askToSignIn.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
      mocks.pollApproval.mockResolvedValue({ state: 'waiting' });
      const m2 = mountFlow();
      const p1 = m2.get().askOwner();
      await act(async () => { await Promise.resolve(); });
      const p2 = m2.get().askOwner();
      await act(async () => { await Promise.resolve(); });
      await act(async () => {
        second.resolve({ ok: true, approval: { id: 'win', number: '3333' } });
        await p2;
      });
      await act(async () => {
        first.resolve({ ok: true, approval: { id: 'lose', number: '4444' } });
        await p1;
      });
      expect(mocks.cancelApproval).toHaveBeenCalledTimes(1);
      expect(mocks.cancelApproval).toHaveBeenCalledWith({ id: 'lose', number: '4444' });
      expect(m2.get().approval?.number).toBe('3333');
      m2.unmount();
    } finally {
      vi.useRealTimers();
    }
  });
});
