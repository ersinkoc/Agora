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
});
