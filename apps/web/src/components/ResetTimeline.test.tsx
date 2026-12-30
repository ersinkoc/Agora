import { beforeEach, expect, it } from 'vitest';
import { renderToStaticMarkup } from 'react-dom/server';
import { setLanguage, t } from '../i18n';
import type { Plan } from '../net/quotaPlans';
import type { QuotaBar } from '../net/quota';
import { firstReset, resetOrder, ResetTimeline } from './ResetTimeline';

const now = Date.UTC(2026, 11, 30, 21);
const minute = 60_000;
const bar = (minutes: number, state: QuotaBar['state'] = 'fresh'): QuotaBar => ({
  key: String(minutes), tool: 'codex', machineId: 'a', machine: 'A', window: minutes > 300 ? 'seven_day' : 'five_hour',
  state, resetsAtMs: now + minutes * minute, ageMs: 0, percent: 73, level: 'normal',
});
const plan = (key: string, ...windows: QuotaBar[]): Plan => ({
  key, group: key, tool: 'codex', agents: [], windows,
  machines: ['a', 'b'].map(id => ({ id, name: id, online: true, lastSeenMs: now })),
});
const draw = (cards: Plan[]) => renderToStaticMarkup(<ResetTimeline cards={cards} now={now} unknown={['claude-code']} />);
beforeEach(() => setLanguage('en'));

it('orders accounts and their windows without reordering Usage or making rows per machine', () => {
  const plans = [plan('second', bar(200)), plan('first', bar(4140), bar(134))];
  const rows = resetOrder(plans, now);
  expect(rows.map(r => r.plan.key)).toEqual(['first', 'second']);
  expect(rows[0]?.windows.map(w => w.bar.key)).toEqual(['134', '4140']);
  expect(plans[1]?.windows[0]?.key).toBe('4140');
  const html = draw(plans);
  expect(html.match(/data-reset-plan=/g)).toHaveLength(2);
  expect(html.match(/role="meter"/g)).toHaveLength(3);
  expect(html).toContain('2 h 14 min');
  expect(html).toContain('data-beyond="true"');
  expect(html.indexOf(t('reset-no-limits'))).toBeGreaterThan(html.lastIndexOf('role="meter"'));
});

it('does not present a stale or offline reading as the next reset', () => {
  const quiet = plan('offline', bar(1));
  const plans = [{ ...quiet, machines: quiet.machines.map(m => ({ ...m, online: false })) }, plan('old', bar(2, 'stale'))];
  expect(firstReset(plans, now)).toBeUndefined();
  expect(firstReset([...plans, plan('live', bar(90))], now)?.plan.key).toBe('live');
  expect(draw(plans)).toContain(t('quota-stale-short'));
});

it('never rolls a passed or missing time forwards or reuses its percentage', () => {
  const html = draw([plan('late', bar(-5, 'reset')), plan('missing', { ...bar(2), resetsAtMs: 0 })]);
  expect(html).toContain('No new reading yet');
  expect(html).toContain(t('quota-reset-unknown'));
  expect(html).not.toContain('role="meter"');
  expect(html).not.toContain('<time');
});

it('uses the rolling 24-hour scale after dark and compact Turkish durations', () => {
  setLanguage('tr');
  const html = draw([plan('work', bar(4140), bar(240))]);
  expect(html).toContain('24 saat');
  expect(html).toContain('7 gün');
  expect(html).toContain('2 gün 21 sa');
  expect(html.match(/data-beyond=/g)).toHaveLength(1);
});
