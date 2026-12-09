import { t } from '../i18n';
import { CRITICAL_PERCENT, WARN_PERCENT, clampPercent, resetsText, windowLabel, type QuotaBar } from '../net/quota';
import { ago } from '../net/time';
import './quotaRings.css';

export const RING_WINDOWS = ['five_hour', 'seven_day'] as const;

export function QuotaRings({ windows, compact = false }: { windows: readonly QuotaBar[]; compact?: boolean }) {
  return <svg className={compact ? 'quota-rings quota-rings--compact' : 'quota-rings'} viewBox="0 0 64 64" aria-hidden="true" focusable="false">
    {RING_WINDOWS.map((window, i) => {
      const reading = windows.find((b) => b.window === window);
      const percent = reading?.state === 'fresh' ? clampPercent(reading.percent ?? 0) : 0;
      const tone = percent >= 100 ? 'exhausted' : percent >= CRITICAL_PERCENT ? 'critical' : percent >= WARN_PERCENT ? 'high' : 'normal';
      const radius = i === 0 ? 17 : 27;
      const width = i === 0 ? 6 : 8;
      return <g key={window} data-window={window} data-state={reading?.state ?? 'unknown'}>
        <circle className="quota-rings__track" cx="32" cy="32" r={radius} strokeWidth={width} />
        {percent > 0 && <circle className="quota-rings__fill" data-tone={tone} cx="32" cy="32" r={radius} strokeWidth={width}
          pathLength="100" strokeDasharray={`${percent} 100`} transform="rotate(-90 32 32)" />}
      </g>;
    })}
  </svg>;
}

/** The compact view gives both windows in text alongside the decorative rings. */
export function QuotaRingDetails({ windows, now }: { windows: readonly QuotaBar[]; now: number }) {
  return <div className="quota-ring-details">
    <QuotaRings windows={windows} compact />
    <dl>
      {RING_WINDOWS.map((window) => {
        const reading = windows.find((b) => b.window === window);
        const value = !reading ? t('quota-no-reading') : reading.state === 'reset' ? t('quota-reset')
          : reading.state === 'stale' ? t('quota-stale') : t('quota-percent', { percent: reading.percent ?? 0 });
        return <div key={window}>
          <dt>{windowLabel(window)}</dt>
          <dd>{value}{reading?.state === 'fresh' && reading.percent === 100 ? ` · ${t('quota-view-state-exhausted')}` : ''}</dd>
          {reading && <dd className="text-muted">
            {reading.state === 'fresh' && <span className="block">{resetsText(reading.resetsAtMs, now)}</span>}
            {t('quota-observed', { when: ago(now - reading.ageMs, now) })}
          </dd>}
        </div>;
      })}
    </dl>
  </div>;
}
