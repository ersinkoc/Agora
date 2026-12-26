// @vitest-environment jsdom
// t-13705: Activity says what it shows of the trail: that older rows are left out (F519063) and, for one person, that nothing was
// done by them rather than that nothing happened (F519064).
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import type { AuditResult, AuditRow } from '../net/audit';
import { AuditPage } from './AuditPage';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); setLanguage('en'); });

const rows = (n: number): AuditRow[] => Array.from({ length: n }, (_, i) => ({ id: n - i, atMs: (n - i) * 1000, who: 'eda', session: '', action: 'AgentStop', node: 'n1', agentId: '', outcome: 'ok' }));
async function show(load: (who: string) => Promise<AuditResult>) {
  await act(async () => { root.render(<AuditPage load={load} />); });
  await act(async () => { await new Promise((r) => setTimeout(r, 10)); }); // the page asks on a timer
}

describe('Activity', () => {
  it('says that older rows are left out when it shows only the newest (F519063)', async () => {
    await show(async () => ({ ok: true, rows: rows(500), older: true }));
    expect(host.querySelectorAll('li')).toHaveLength(500);
    expect(host.textContent).toContain(t('audit-older-left-out', { count: 500 }));
    await show(async () => ({ ok: true, rows: rows(3), older: false }));
    expect(host.textContent).not.toContain(t('audit-older-left-out', { count: 3 }));
  });
  it('says the first owner and how someone signed in in words, and finds the owner by the word shown (t-15535)', async () => {
    const asked: string[] = [];
    const trail: AuditRow[] = [
      { ...rows(1)[0]!, id: 3, who: 'owner', action: 'sign_in', node: 'code 203.0.113.1 firefox/android' },
      { ...rows(1)[0]!, id: 2, action: 'sign_in', node: 'passkey - safari/macos' },
      { ...rows(1)[0]!, id: 1, action: 'plugin.add', node: 'code my plugin' },
    ];
    await show(async (who) => { asked.push(who); return { ok: true, rows: trail, older: false }; });
    const [first, second, third] = [...host.querySelectorAll('li')].map((li) => li.textContent);
    expect(first).toContain('Owner');
    expect(first).toContain('Code · 203.0.113.1 · Firefox on Android');
    expect(second).toContain('eda');
    expect(second).toContain('Passkey · Safari on macOS');
    // Another action's free name stays as it is.
    expect(third).toContain('code my plugin');
    const input = host.querySelector('input')!;
    for (const word of ['Owner', 'owner', 'eda']) {
      await act(async () => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, word);
        input.dispatchEvent(new Event('input', { bubbles: true }));
      });
      await act(async () => { await new Promise((r) => setTimeout(r, 300)); });
    }
    expect(asked).toEqual(['', 'owner', 'owner', 'eda']);
  });
  it('says, for one person, that nothing was done by them rather than that nothing happened (F519064)', async () => {
    const asked: string[] = [];
    await show(async (who) => { asked.push(who); return { ok: true, rows: who ? [] : rows(3), older: false }; });
    const input = host.querySelector('input')!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'zeynep');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => { await new Promise((r) => setTimeout(r, 300)); });
    expect(asked.at(-1)).toBe('zeynep');
    expect(host.textContent).not.toContain(t('audit-empty'));
    expect(host.textContent).toContain(t('audit-empty-person', { who: 'zeynep' }));
    // A name typed as people write it is said as the id it was asked as (F519062).
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, 'Zeynep K.');
      input.dispatchEvent(new Event('input', { bubbles: true }));
    });
    await act(async () => { await new Promise((r) => setTimeout(r, 300)); });
    expect(asked.at(-1)).toBe('Zeynep K.');
    expect(host.textContent).toContain(t('audit-empty-person', { who: 'zeynep-k' }));
    // With nobody chosen, an empty trail still says nothing has happened.
    await show(async () => ({ ok: true, rows: [], older: false }));
    act(() => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(input, ''); input.dispatchEvent(new Event('input', { bubbles: true })); });
    await act(async () => { await new Promise((r) => setTimeout(r, 30)); });
    expect(host.textContent).toContain(t('audit-empty'));
  });
});
