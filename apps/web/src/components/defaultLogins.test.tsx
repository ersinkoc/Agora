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
