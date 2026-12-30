// A row is an account as Usage knows it. Percentages describe consumption; only the position of the dot describes time.
import { useState } from 'react';
import { getLanguage, t } from '../i18n';
import { visible } from '../net/hidden';
import { planName, planOffline, type Plan } from '../net/quotaPlans';
import { resetShortText, resetsText, toolName, untilText, windowLabel, type QuotaBar } from '../net/quota';
import { Card, Meter, SegmentedControl } from './kit';
import { Icon } from './Icon';
import './resetTimeline.css';

const DAY = 86_400_000;
type Scale = 'day' | 'week';
const valid = (at: number) => at > 0 && at <= 8.64e15;

/** Nothing inferred from the length of a period. Even a past window has no known *next* reset. */
export function resetOrder(plans: readonly Plan[], now: number) {
  return plans.map(plan => {
    const offline = planOffline(plan);
    const windows = plan.windows.map(bar => ({
      bar, old: offline || bar.state === 'stale',
      at: valid(bar.resetsAtMs) && bar.resetsAtMs > now && bar.state !== 'reset' ? bar.resetsAtMs : Infinity,
    })).sort((a, b) => a.at - b.at);
    return { plan, windows, next: windows[0]?.at ?? Infinity };
  }).sort((a, b) => a.next - b.next);
}

export function firstReset(plans: readonly Plan[], now: number) {
  let first: { plan: Plan; bar: QuotaBar } | undefined;
  for (const plan of plans) {
    if (planOffline(plan)) continue;
    for (const bar of plan.windows) {
      if (bar.state === 'fresh' && valid(bar.resetsAtMs) && bar.resetsAtMs > now &&
        (!first || bar.resetsAtMs < first.bar.resetsAtMs)) first = { plan, bar };
    }
  }
  return first;
}

function Axis({ now, span }: { now: number; span: number }) {
  const format = new Intl.DateTimeFormat(getLanguage(), span === DAY
    ? { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }
    : { day: 'numeric', month: 'short' });
  const marks = span === DAY ? [0, 6, 12, 18, 24] : [0, 2, 4, 7];
  return <div className="reset-axis">{marks.map(n => {
    const f = n / (span === DAY ? 24 : 7);
    return <span key={n} style={{ insetInlineStart: `${100 * f}%` }}>{n ? format.format(now + span * f) : t('reset-now')}</span>;
  })}</div>;
}

function WindowLine({ item: { bar, at, old }, now, span }: {
  item: ReturnType<typeof resetOrder>[number]['windows'][number]; now: number; span: number;
}) {
  const label = windowLabel(bar.window);
  if (!Number.isFinite(at)) return <li className="reset-window">
    <span>{label}{old && <> · {t('quota-stale-short')}</>}</span>
    <span className="reset-note">{valid(bar.resetsAtMs) ? t('reset-passed', { when: resetShortText(bar.resetsAtMs, now) }) : t('quota-reset-unknown')}</span>
  </li>;
  const beyond = at - now > span;
  const time = resetsText(at, now);
  return <li className="reset-window" data-old={old || undefined} data-beyond={beyond || undefined}>
    <div className="reset-use">
      {bar.percent === undefined ? label : <Meter label={label} percent={bar.percent} />}
      {old && <span className="reset-note">{t('quota-stale-short')}</span>}
    </div>
    <div className="reset-rail" aria-hidden="true">
      <span style={{ width: `${Math.min(1, (at - now) / span) * 100}%` }} />
    </div>
    <time dateTime={new Date(at).toISOString()} title={time}>
      <span className="sr-only">{time}</span>
      <strong aria-hidden="true">{untilText(at - now)}</strong> <span aria-hidden="true">{resetShortText(at, now)}</span>
    </time>
  </li>;
}

export interface ResetData { cards: readonly Plan[]; unknown: readonly string[]; now: number }

export function ResetTimeline({ cards, unknown, now }: ResetData) {
  const [scale, setScale] = useState<Scale>('day');
  const span = scale === 'day' ? DAY : 7 * DAY;
  const first = firstReset(cards, now);
  const rows = resetOrder(cards, now);
  return <Card density="flush" className="reset-card" label={t('reset-title')}>
    <section data-reset-timeline={scale}>
      <div className="reset-head">
        <h3>{t('reset-title')}</h3>
        <SegmentedControl<Scale> label={t('reset-range')} value={scale} onChange={setScale} items={[
          { value: 'day', label: t('reset-day') }, { value: 'week', label: t('reset-week') },
        ]} />
      </div>
      {first && <div className="reset-first">
        <Icon name="history" />
        <span>{t('reset-first')} · <bdi>{toolName(first.plan.tool)}</bdi> · <bdi>{visible(planName(first.plan))}</bdi> · {windowLabel(first.bar.window)}</span>
        <strong>{t('reset-when', { time: untilText(first.bar.resetsAtMs - now), when: resetShortText(first.bar.resetsAtMs, now) })}</strong>
      </div>}
      {rows.length > 0 && <div className="reset-headings" aria-hidden="true">
        <span>{t('reset-plan')}</span><span>{t('reset-usage')}</span>
        <Axis now={now} span={span} /><span>{t('reset-time')}</span>
      </div>}
      <ol className="reset-plans">
        {rows.map(({ plan, windows }) => <li className="reset-plan" key={plan.key} data-reset-plan="">
          <div className="reset-name"><bdi>{toolName(plan.tool)}</bdi><bdi>{visible(planName(plan))}</bdi></div>
          <ul>{windows.map(item => <WindowLine key={item.bar.key} item={item} now={now} span={span} />)}</ul>
        </li>)}
        {unknown.map(tool => <li className="reset-plan" key={tool}>
          <div className="reset-name"><bdi>{toolName(tool)}</bdi></div><span className="reset-note">{t('reset-no-limits')}</span>
        </li>)}
      </ol>
      {!rows.length && !unknown.length && <p className="reset-note">{t('usage-limits-empty')}</p>}
      {rows.length > 0 && <div className="reset-legend" aria-hidden="true">
        <span>{t('reset-marker')}</span>
        {rows.some(row => row.windows.some(w => Number.isFinite(w.at) && w.at - now > span)) &&
          <span>{t('reset-beyond')}</span>}
        <span>{t('reset-local')}</span>
      </div>}
    </section>
  </Card>;
}
