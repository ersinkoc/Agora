// @vitest-environment jsdom
// ADR-0156 slice 2 (t-2155): the Usage panel's machine rows show the group the owner put each machine's plan in, read once from the hub
// (the owner of the whole hub only); a window that cannot read them shows none, never a guessed one.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { QuotaObs } from '../net/quota';
import { groupsOf, setQuotaViewAccess, type GroupWord } from '../net/quotaView';
import { QuotaProvider, QuotaSection } from './Quota';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setQuotaViewAccess(undefined); });

const at = Date.now();
// Different reset times: two logins, so without a group they stay two cards (the same times would fold them, ADR-0156 Amendment A).
const obs = (machineId: string): QuotaObs => ({ machineId, tool: 'claude-code', window: 'five_hour', usedPercent: 40, resetsAtMs: at + (machineId === 'n2' ? 7_200_000 : 3_600_000), observedAtMs: at - 60_000 });
const names = new Map([['n1', 'Laptop'], ['n2', 'Build server']]);
const words: GroupWord[] = [
  { machine: 'n1', kind: 'claude-code', account: 'acct-1', group: 'team-max' },
  { machine: 'n1', kind: 'claude-code', account: '', group: 'team-max' },
  { machine: 'n1', kind: 'codex', account: '', group: 'other' },
  { machine: 'n2', kind: 'claude-code', account: 'acct-2', group: '' },
  { machine: 'n2', kind: 'claude-code', account: '', group: 'team-max' },
];
const flush = () => act(async () => { for (let i = 0; i < 4; i++) await Promise.resolve(); });

describe('the Usage panel\'s group labels (ADR-0156 slice 2, t-2155)', () => {
  it('names each group once per machine and kind, never a cleared one', () => {
    expect(groupsOf(words, 'n1', 'claude-code')).toEqual(['team-max']);
    expect(groupsOf(words, 'n1', 'codex')).toEqual(['other']);
    expect(groupsOf(words.filter((w) => w.account), 'n2', 'claude-code')).toEqual([]);
  });

  it('shows owner-named groups across machines while group words are available', async () => {
    const groups = vi.fn(async () => words);
    act(() => setQuotaViewAccess({ view: vi.fn(), groups }));
    act(() => root.render(<QuotaProvider obs={[obs('n1'), obs('n2')]} machines={names}><QuotaSection fleet={[]} /></QuotaProvider>));
    await flush();
    expect(groups).toHaveBeenCalledTimes(1);
    const cards = host.querySelectorAll('[data-quota-plan]');
    expect(cards).toHaveLength(1);
    expect(cards[0]?.textContent).toContain('Laptop');
    expect(cards[0]?.textContent).toContain('Build server');
    expect(cards[0]?.textContent).toContain(t('quota-group-label', { group: 'team-max' }));
    expect(host.textContent).not.toContain('acct-');
    expect(host.textContent).not.toContain(t('quota-group-label', { group: 'other' }));
    act(() => setQuotaViewAccess({ view: vi.fn() }));
    await flush();
    expect(host.textContent).not.toContain(t('quota-group-label', { group: 'team-max' }));
    expect(host.querySelectorAll('[data-quota-plan]')).toHaveLength(2);
  });
});
