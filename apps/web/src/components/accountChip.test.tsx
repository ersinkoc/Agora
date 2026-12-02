// @vitest-environment jsdom
// ADR-0134 decision 4 (M3.10): which of its machine's accounts an agent runs under, kept from the snapshot and the start, and named in
// its pane by the owner's label.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage } from '../i18n';
import { applyEvent, fromSnapshot, tiles } from '../net/view';
import { forgetAccountLabels, rememberAccounts, setAccountResolver } from '../net/accounts';
import { AccountChip } from './AccountChip';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLDivElement;
beforeEach(() => { setLanguage('en'); forgetAccountLabels(); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); forgetAccountLabels(); });
const WORK = 'acct-0123456789abcdef';
const flush = () => act(async () => { await Promise.resolve(); await Promise.resolve(); });

describe('an agent\'s account', () => {
  it('is kept from the snapshot and from a start, only as a well-formed id', () => {
    const v = fromSnapshot({ pos: 1, agents: [
      { agentId: 'n1/a1', nodeId: 'n1', kind: 'codex', running: true, accountId: WORK },
      { agentId: 'n1/a2', nodeId: 'n1', kind: 'codex', running: true, accountId: '../etc' },
    ] });
    applyEvent(v, 2, { producerId: 'n1', body: 'agentStarted', agentStarted: { agentId: 'a3', nodeId: 'n1', kind: 'codex', accountId: WORK } } as never);
    applyEvent(v, 3, { producerId: 'n1', body: 'agentStarted', agentStarted: { agentId: 'a4', nodeId: 'n1', kind: 'codex' } } as never);
    const by = (id: string) => tiles(v).find((t) => t.id === id)?.account;
    expect(by('n1/a1')).toBe(WORK);
    expect(by('n1/a2')).toBeUndefined();
    expect(by('n1/a3')).toBe(WORK);
    expect(by('n1/a4')).toBeUndefined();
  });

  it('is named by its label, asking the machine once when the window has not seen it', async () => {
    const resolve = vi.fn(async () => [{ id: WORK, label: 'Work', status: 'ready' as const, chosen: true }]);
    setAccountResolver(resolve);
    const agent = { account: WORK, machineId: 'n1', kind: 'codex' };
    act(() => root.render(<><AccountChip agent={agent} /><AccountChip agent={agent} /></>));
    expect(host.textContent).toContain('An account of this machine');
    await flush();
    expect(host.textContent).toContain('Account: Work');
    expect(resolve).toHaveBeenCalledTimes(1);
    expect(resolve).toHaveBeenCalledWith('n1', 'codex');
  });

  it('shows nothing without an account, and a label already seen without asking', () => {
    const resolve = vi.fn(async () => []);
    setAccountResolver(resolve);
    act(() => root.render(<AccountChip agent={{ machineId: 'n1', kind: 'codex' }} />));
    expect(host.innerHTML).toBe('');
    rememberAccounts('n1', [{ id: WORK, label: 'Home', status: 'ready', chosen: false }]);
    act(() => root.render(<AccountChip agent={{ account: WORK, machineId: 'n1', kind: 'codex' }} />));
    expect(host.textContent).toContain('Account: Home');
    expect(resolve).not.toHaveBeenCalled();
  });
});
