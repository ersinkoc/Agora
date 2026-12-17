// @vitest-environment jsdom
// ADR-0156 Amendment A (t-10166): machines of one account are one card in the owner's window, by their readings, and the owner's two
// statements are one click each. The card says which machines, why, and keeps each machine's own reading one expansion away.
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setLanguage, t } from '../i18n';
import { accountsSnapshot, resetAccounts, wordsOf } from '../net/accountWords';
import type { QuotaObs } from '../net/quota';
import { QuotaProvider, QuotaSection } from './Quota';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;
beforeEach(() => { localStorage.clear(); resetAccounts(); setLanguage('en'); host = document.createElement('div'); document.body.append(host); root = createRoot(host); });
afterEach(() => { act(() => root.unmount()); host.remove(); localStorage.clear(); resetAccounts(); });

const NOW = 1_800_000_000_000;
const DAY = 86_400_000;
const week = (machineId: string, percent: number, offsetMs: number, days = 3): QuotaObs => (
  { machineId, tool: 'codex', window: 'seven_day', usedPercent: percent, resetsAtMs: NOW + days * DAY + offsetMs, observedAtMs: NOW - 60_000 }
);
const names = new Map([['n1', 'Laptop'], ['n2', 'Build server'], ['n3', 'Mac']]);
const render = (obs: QuotaObs[]) => act(() => root.render(<QuotaProvider obs={obs} machines={names} fixedNow={NOW}><QuotaSection fleet={[]} /></QuotaProvider>));
const buttons = () => [...host.querySelectorAll('button')].map((b) => b.textContent);
const click = (label: string) => act(() => { [...host.querySelectorAll('button')].find((b) => b.textContent === label)?.click(); });

describe('the card of machines of one account', () => {
  it('folds machines whose readings agree into one card, with the names, the reason and each reading', () => {
    render([week('n1', 40, 0), week('n2', 41, 2000), week('n3', 40, 1000)]);
    const cards = host.querySelectorAll('[data-quota-plan]');
    expect(cards).toHaveLength(1);
    expect(cards[0]?.textContent).toContain(t('quota-also-on', { machines: 'Build server, Laptop, Mac' }));
    expect(cards[0]?.textContent).toContain(t('quota-fold-why-readings'));
    expect(cards[0]?.querySelectorAll('details li strong')).toHaveLength(3);
    expect(buttons()).toEqual([t('quota-fold-confirm'), t('quota-fold-apart')]);
  });

  it('keeps two logins as two cards, with no fold text and no buttons', () => {
    render([week('n1', 40, 0, 3), week('n2', 40, 0, 1)]);
    expect(host.querySelectorAll('[data-quota-plan]')).toHaveLength(2);
    expect(host.textContent).not.toContain(t('quota-fold-why-readings'));
    expect(buttons()).toEqual([]);
  });

  it('"These are one account" keeps the fold as the owner\'s word; "Not the same account" splits it and stays split', () => {
    const obs = [week('n1', 40, 0), week('n2', 41, 2000)];
    render(obs);
    click(t('quota-fold-confirm'));
    expect(wordsOf(accountsSnapshot()).map((w) => [w.state, w.machines])).toEqual([['one', ['n1', 'n2']]]);
    expect(host.textContent).toContain(t('quota-fold-why-owner'));
    expect(buttons()).toEqual([t('quota-fold-apart')]);
    click(t('quota-fold-apart'));
    expect(wordsOf(accountsSnapshot()).map((w) => w.state)).toEqual(['apart']);
    expect(host.querySelectorAll('[data-quota-plan]')).toHaveLength(2);
    expect(host.textContent).not.toContain(t('quota-fold-why-readings'));
    // Each of the two cards says so and offers the way back; Undo takes the word back and the readings fold them again.
    expect(host.querySelectorAll('[data-quota-apart]')).toHaveLength(2);
    expect(host.querySelector('[data-quota-apart]')?.textContent).toContain(t('quota-fold-kept-apart', { machines: 'Laptop' }));
    click(t('quota-fold-undo'));
    expect(wordsOf(accountsSnapshot())).toEqual([]);
    expect(host.querySelectorAll('[data-quota-plan]')).toHaveLength(1);
    expect(host.querySelector('[data-quota-apart]')).toBeNull();
  });

  it('a confirmed card whose readings now differ stays one card and says so', () => {
    const obs = [week('n1', 64, 0, 3), week('n2', 40, 0, 1)];
    render(obs);
    act(() => { /* the owner's word, as a click on a card that folded earlier would leave it */
      localStorage.setItem('agora.accounts.v1', JSON.stringify({ 'agora-accounts': 1, words: { k: { tool: 'codex', machines: ['n1', 'n2'], state: 'one', at: 1 } } }));
      resetAccounts();
    });
    render(obs);
    expect(host.querySelectorAll('[data-quota-plan]')).toHaveLength(1);
    expect(host.querySelector('[data-state="differs"]')?.textContent).toBe(t('quota-fold-differs'));
  });
});
