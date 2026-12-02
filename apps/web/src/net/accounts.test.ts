import { describe, expect, it } from 'vitest';
import { accountRefusal, accountsOf, isAccountId } from './accounts';

describe('a machine\'s accounts as the window takes them (ADR-0134 decision 4)', () => {
  it('keeps well-formed ids of the kind asked for, once each, with plain labels and known statuses', () => {
    const rows = accountsOf('codex', [
      { id: 'acct-0123456789abcdef', kind: 'codex', label: 'Work‮\nplan', status: 1, chosen: true },
      { id: 'acct-0123456789abcdef', kind: 'codex', label: 'again', status: 2 },
      { id: 'acct-fedcba9876543210', kind: 'codex', label: '', status: 'ACCOUNT_STATUS_NEEDS_LOGIN' },
      { id: 'acct-1111111111111111', kind: 'claude-code', label: 'other kind', status: 1 },
      { id: '../acct-0123456789abcdef', kind: 'codex', label: 'bad', status: 1 },
      { id: 'acct-0123456789ABCDEF', kind: 'codex', label: 'upper', status: 1 },
      { id: 'acct-2222222222222222', kind: 'codex', label: 'odd', status: 99 },
    ]);
    expect(rows.map((r) => [r.id, r.status, r.chosen])).toEqual([
      ['acct-0123456789abcdef', 'ready', true],
      ['acct-fedcba9876543210', 'needs-login', false],
      ['acct-2222222222222222', 'unknown', false],
    ]);
    expect(rows[0]!.label).not.toMatch(/[\n‮]/);
    expect(rows[1]!.label).toBe('acct-fedcba9876543210'); // no label: its id
    expect(accountsOf('codex', undefined)).toEqual([]);
    expect(isAccountId('none')).toBe(false);
  });

  it('words a refused account by the machine\'s reason', () => {
    expect(accountRefusal({ code: 'agent.account_unavailable', params: { reason: 'missing' } })).toBe('start-account-missing');
    expect(accountRefusal({ params: { reason: 'no_isolation' } })).toBe('start-account-no-isolation');
    expect(accountRefusal({ params: { reason: 'confinement' } })).toBe('start-account-confined');
    expect(accountRefusal({ params: { reason: 'unreadable' } })).toBe('start-account-refused');
    expect(accountRefusal(undefined)).toBe('start-account-refused');
  });
});
