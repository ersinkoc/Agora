// @vitest-environment jsdom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { expect, it, vi } from 'vitest';
import { agora } from '../gen/agora.js';
import { setLanguage } from '../i18n';
import { DefaultLoginAccess, DefaultLoginsSection } from './DefaultLogins';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

it('shows a distinct login on each supported machine and drops the results when access ends', async () => {
  setLanguage('en');
  const status = agora.v1.AccountStatus.ACCOUNT_STATUS_READY;
  const read = vi.fn(async (id: string) => [{
    kind: 'test-tool', name: 'Test subscription tool', login: { status, email: `${id}@example.test` },
  }]);
  const pending = [
    { id: 'linux', name: 'Linux', online: true, supported: true },
    { id: 'mac', name: 'Mac', online: true, supported: true },
    { id: 'old', name: 'Older node', online: true, supported: false },
    { id: 'offline', name: 'Offline node', online: false, supported: true },
  ];
  const inventory = JSON.stringify(pending);
  const el = document.createElement('div');
  const root = createRoot(el);
  try {
    await act(async () => root.render(<DefaultLoginAccess.Provider value={{ read, inventory }}><DefaultLoginsSection /></DefaultLoginAccess.Provider>));
    expect(read.mock.calls.flat().sort()).toEqual(['linux', 'mac']);
    expect(el.querySelector('li:nth-child(1)')?.textContent).toBe('LinuxTest subscription toollinux@example.test');
    expect(el.querySelector('li:nth-child(2)')?.textContent).toBe('MacTest subscription toolmac@example.test');
    expect(el.textContent).toContain('Account info unavailable');
    expect(el.textContent).toContain('Machine offline');

    await act(async () => root.render(<DefaultLoginsSection />));
    expect(el.textContent).toBe('');
    expect(read).toHaveBeenCalledTimes(2);
  } finally {
    await act(async () => root.unmount());
  }
});

const pollMs = 5 * 60_000;

it.each(['slow', 'failed'] as const)('polls subscription accounts without overlapping a %s refresh', async (first) => {
  vi.useFakeTimers();
  setLanguage('en');
  const root = createRoot(document.createElement('div'));
  const inventory = JSON.stringify(['a', 'b', 'c', 'd', 'e'].map((id) => ({ id, name: id, online: true, supported: true })));
  let finish: () => void = () => {};
  const pending = new Promise<void>((resolve) => { finish = resolve; });
  let slow = first === 'slow';
  const read = vi.fn(async (_id: string) => {
    if (slow) await pending;
    if (first === 'failed') throw new Error('test read failed');
    return [];
  });
  const calls = () => read.mock.calls.map(([id]) => id);
  const tick = () => act(async () => { await vi.advanceTimersByTimeAsync(pollMs); });
  try {
    await act(async () => root.render(<DefaultLoginAccess.Provider value={{ read, inventory }}><DefaultLoginsSection /></DefaultLoginAccess.Provider>));
    if (first === 'slow') {
      expect(calls()).toEqual(['a', 'b', 'c', 'd']);
      await tick();
      expect(calls(), 'the timer must not start more reads while the four workers are still busy').toEqual(['a', 'b', 'c', 'd']);
      slow = false;
      await act(async () => finish());
      expect(calls()).toEqual(['a', 'b', 'c', 'd', 'e']);
    } else {
      expect(calls()).toEqual(['a', 'b', 'c', 'd', 'e']);
    }
    await tick();
    expect(calls()).toEqual(['a', 'b', 'c', 'd', 'e', 'a', 'b', 'c', 'd', 'e']);
    await act(async () => root.render(<DefaultLoginsSection />));
    await tick();
    expect(read).toHaveBeenCalledTimes(10);
  } finally {
    await act(async () => { finish(); root.unmount(); });
    vi.useRealTimers();
  }
});
